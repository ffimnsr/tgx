//! Human-readable text for Telegram `MessageAction` service messages.
//!
//! Mirrors the wording used by Telegram Desktop's `HistoryItem` service text
//! preparation so raw TL debug output never reaches the chat UI.

use grammers_client::message::Message as GrammersMessage;
use grammers_client::peer::Peer as GrammersPeer;
use grammers_client::tl::enums::{ChatTheme, MessageAction as Action, PhoneCallDiscardReason};
use grammers_session::types::PeerId as SessionPeerId;

use crate::convert::convert_peer;

struct ServiceContext {
    from: String,
    outgoing: bool,
    broadcast: bool,
    sender_bare: Option<i64>,
}

impl ServiceContext {
    fn from_message(message: &GrammersMessage) -> Self {
        let outgoing = message.outgoing();
        let from = message
            .sender()
            .map(convert_peer)
            .map(|peer| peer.display_name)
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| {
                if outgoing {
                    "You".to_string()
                } else {
                    "Someone".to_string()
                }
            });
        let sender_bare = message.sender_id().and_then(|id| {
            if id == SessionPeerId::self_user() {
                None
            } else {
                id.bare_id()
            }
        });
        let broadcast = matches!(message.peer(), Some(GrammersPeer::Channel(_)));
        Self {
            from,
            outgoing,
            broadcast,
            sender_bare,
        }
    }
}

pub(crate) fn render_service_action(message: &GrammersMessage, action: &Action) -> String {
    render_action(&ServiceContext::from_message(message), action)
}

fn render_action(ctx: &ServiceContext, action: &Action) -> String {
    let from = ctx.from.as_str();
    match action {
        Action::Empty => "Service message".to_string(),
        Action::ChatCreate(data) => {
            format!("{from} created the group «{}»", data.title)
        }
        Action::ChatEditTitle(data) => {
            if ctx.broadcast {
                format!("Channel name was changed to «{}»", data.title)
            } else {
                format!("{from} changed group name to «{}»", data.title)
            }
        }
        Action::ChatEditPhoto(_) => {
            if ctx.broadcast {
                "Channel photo updated".to_string()
            } else {
                format!("{from} updated group photo")
            }
        }
        Action::ChatDeletePhoto => {
            if ctx.broadcast {
                "Channel photo removed".to_string()
            } else {
                format!("{from} removed group photo")
            }
        }
        Action::ChatAddUser(data) => {
            if data.users.len() == 1 && ctx.sender_bare == Some(data.users[0]) {
                format!("{from} joined the group")
            } else {
                match data.users.len() {
                    0 => format!("{from} added somebody"),
                    1 => format!("{from} added a member"),
                    count => format!("{from} added {count} members"),
                }
            }
        }
        Action::ChatDeleteUser(data) => {
            if ctx.sender_bare == Some(data.user_id) {
                format!("{from} left the group")
            } else {
                format!("{from} removed a member")
            }
        }
        Action::ChatJoinedByLink(_) => {
            format!("{from} joined the group via invite link")
        }
        Action::ChannelCreate(data) => {
            if ctx.broadcast {
                "Channel created".to_string()
            } else {
                format!("{from} created the group «{}»", data.title)
            }
        }
        Action::ChatMigrateTo(_) => "Group migrated to a supergroup".to_string(),
        Action::ChannelMigrateFrom(data) => {
            format!("Group migrated from «{}»", data.title)
        }
        Action::PinMessage => format!("{from} pinned a message"),
        Action::HistoryClear => format!("{from} cleared the chat history"),
        Action::GameScore(data) => format!("{from} scored {}", data.score),
        Action::PaymentSentMe(data) => {
            format!(
                "Payment of {} sent",
                format_amount(data.total_amount, &data.currency)
            )
        }
        Action::PaymentSent(data) => {
            format!(
                "{from} transferred {}",
                format_amount(data.total_amount, &data.currency)
            )
        }
        Action::PhoneCall(data) => {
            let kind = if data.video { "video call" } else { "call" };
            if let Some(duration) = data.duration {
                format!(
                    "{from} ended a {kind} ({})",
                    format_duration(duration.max(0) as i64)
                )
            } else if matches!(data.reason, Some(PhoneCallDiscardReason::Missed)) {
                format!("Missed call from {from}")
            } else {
                format!("{from} started a {kind}")
            }
        }
        Action::ScreenshotTaken => {
            if ctx.outgoing {
                "You took a screenshot!".to_string()
            } else {
                format!("{from} took a screenshot!")
            }
        }
        Action::CustomAction(data) => {
            if data.message.trim().is_empty() {
                "Service message".to_string()
            } else {
                data.message.clone()
            }
        }
        Action::BotAllowed(data) => {
            if data.attach_menu {
                "Bot added to the attachment menu.".to_string()
            } else if data.from_request {
                "Bot allowed from request.".to_string()
            } else if let Some(domain) = &data.domain {
                format!("You allowed this bot to message you when you logged in on {domain}.")
            } else {
                "Bot allowed to message you.".to_string()
            }
        }
        Action::SecureValuesSentMe(_) => "You received secure documents".to_string(),
        Action::SecureValuesSent(_) => format!("{from} sent secure documents"),
        Action::ContactSignUp => format!("{from} joined Telegram"),
        Action::GeoProximityReached(data) => {
            format!(
                "{from} is now within {}",
                format_distance(data.distance.max(0))
            )
        }
        Action::GroupCall(data) => {
            if let Some(duration) = data.duration {
                let duration = format_duration(duration.max(0) as i64);
                if ctx.broadcast {
                    format!("Live stream finished ({duration})")
                } else {
                    format!("{from} ended the video chat ({duration})")
                }
            } else if ctx.broadcast {
                "Live stream started".to_string()
            } else {
                format!("{from} started a video chat")
            }
        }
        Action::InviteToGroupCall(data) => match data.users.len() {
            0 => format!("{from} updated the video chat invite"),
            1 => format!("{from} invited a participant to the video chat"),
            count => format!("{from} invited {count} participants to the video chat"),
        },
        Action::SetMessagesTtl(data) => {
            if data.period <= 0 {
                if ctx.broadcast {
                    "Messages in this channel will no longer be automatically deleted".to_string()
                } else if ctx.outgoing {
                    "You disabled the auto-delete timer".to_string()
                } else {
                    format!("{from} disabled the auto-delete timer")
                }
            } else {
                let duration = format_duration(data.period as i64);
                if ctx.broadcast {
                    format!(
                        "Messages in this channel will be automatically deleted after {duration}"
                    )
                } else if ctx.outgoing {
                    format!("You set messages to auto-delete in {duration}")
                } else {
                    format!("{from} set messages to auto-delete in {duration}")
                }
            }
        }
        Action::GroupCallScheduled(_) => {
            if ctx.broadcast {
                "Live stream scheduled".to_string()
            } else {
                format!("{from} scheduled a video chat")
            }
        }
        Action::SetChatTheme(data) => {
            let emoticon = match &data.theme {
                ChatTheme::Theme(theme) => theme.emoticon.as_str(),
                ChatTheme::UniqueGift(_) => "",
            };
            if emoticon.is_empty() {
                format!("{from} disabled the chat theme")
            } else {
                format!("{from} changed the chat theme to {emoticon}")
            }
        }
        Action::ChatJoinedByRequest => {
            if ctx.outgoing {
                if ctx.broadcast {
                    "Your request to join the channel was approved".to_string()
                } else {
                    "Your request to join the group was approved".to_string()
                }
            } else {
                format!("{from} was accepted to the group")
            }
        }
        Action::WebViewDataSentMe(data) => format!(
            "Data from the \"{}\" button was transferred to the bot.",
            data.text
        ),
        Action::WebViewDataSent(data) => format!(
            "Data from the \"{}\" button was transferred to the bot.",
            data.text
        ),
        Action::GiftPremium(data) => {
            format!("{from} sent a {}-month Premium gift", data.days)
        }
        Action::TopicCreate(data) => {
            if data.title_missing || data.title.is_empty() {
                "Topic created".to_string()
            } else {
                format!("The topic \"{}\" was created", data.title)
            }
        }
        Action::TopicEdit(data) => {
            if let Some(closed) = data.closed {
                if closed {
                    format!("{from} closed the topic")
                } else {
                    format!("{from} reopened the topic")
                }
            } else if let Some(hidden) = data.hidden {
                if hidden {
                    "Topic was hidden".to_string()
                } else {
                    "Topic was unhidden".to_string()
                }
            } else if let Some(title) = &data.title {
                format!("{from} renamed the topic to \"{title}\"")
            } else if data.icon_emoji_id.is_some() {
                format!("{from} changed the topic icon")
            } else {
                format!("{from} updated the topic")
            }
        }
        Action::SuggestProfilePhoto(_) => format!("{from} suggested a profile photo"),
        Action::RequestedPeer(_) => format!("{from} shared a chat with a bot"),
        Action::SetChatWallPaper(data) => {
            if ctx.outgoing {
                if data.same {
                    "You kept the same chat wallpaper".to_string()
                } else if data.for_both {
                    "You set a wallpaper for both chats".to_string()
                } else {
                    "You changed the chat wallpaper".to_string()
                }
            } else {
                format!("{from} changed the chat wallpaper")
            }
        }
        Action::GiftCode(data) => {
            if data.boost_peer.is_some() {
                if data.unclaimed {
                    "Giveaway prize is awaiting claim".to_string()
                } else {
                    "Giveaway prize".to_string()
                }
            } else if data.unclaimed {
                "Unclaimed gift".to_string()
            } else if ctx.outgoing {
                "You sent a gift".to_string()
            } else {
                format!("{from} sent you a gift")
            }
        }
        Action::GiveawayLaunch(data) => match data.stars {
            Some(stars) => format!("{from} started a giveaway of {stars} Stars"),
            None => format!("{from} started a giveaway"),
        },
        Action::GiveawayResults(data) => {
            if data.winners_count <= 0 {
                "No winners of the giveaway could be selected.".to_string()
            } else if data.unclaimed_count > 0 {
                "Some winners of the giveaway were randomly selected and received their prize."
                    .to_string()
            } else {
                let winners = if data.winners_count == 1 {
                    "1 winner".to_string()
                } else {
                    format!("{} winners", data.winners_count)
                };
                if data.stars {
                    format!("{winners} of the giveaway received their prize.")
                } else {
                    format!("{winners} of the giveaway received gift codes.")
                }
            }
        }
        Action::BoostApply(data) => {
            if ctx.outgoing {
                "You boosted the group".to_string()
            } else if data.boosts > 1 {
                format!("{from} boosted the group {} times", data.boosts)
            } else {
                format!("{from} boosted the group")
            }
        }
        Action::RequestedPeerSentMe(_) => "Chats shared with a bot".to_string(),
        Action::PaymentRefunded(data) => {
            format!(
                "{from} refunded {}",
                format_amount(data.total_amount, &data.currency)
            )
        }
        Action::GiftStars(data) => {
            if ctx.outgoing {
                format!("You sent a gift of {} Stars", data.stars)
            } else {
                format!("{from} sent you a gift of {} Stars", data.stars)
            }
        }
        Action::PrizeStars(data) => {
            if data.unclaimed {
                "Giveaway prize is awaiting claim".to_string()
            } else {
                format!("You received {} Stars from a giveaway", data.stars)
            }
        }
        Action::StarGift(data) => {
            if data.refunded {
                "Gift was refunded".to_string()
            } else if data.upgraded {
                "Gift was upgraded".to_string()
            } else if ctx.outgoing {
                "You sent a gift".to_string()
            } else {
                format!("{from} sent you a gift")
            }
        }
        Action::StarGiftUnique(data) => {
            if data.craft {
                "You crafted a new gift".to_string()
            } else if data.assigned {
                "Gift is now displayed on the profile".to_string()
            } else if ctx.outgoing {
                "You sent a unique collectible".to_string()
            } else {
                format!("{from} sent you a unique collectible")
            }
        }
        Action::PaidMessagesRefunded(data) => {
            if ctx.outgoing {
                format!("You refunded {} Stars", data.stars)
            } else {
                format!("{from} refunded {} Stars to you", data.stars)
            }
        }
        Action::PaidMessagesPrice(data) => {
            if data.stars > 0 {
                format!(
                    "Messages now cost {} Star(s) each in this group.",
                    data.stars
                )
            } else {
                "Messages are now free in this group.".to_string()
            }
        }
        Action::ConferenceCall(data) => {
            if data.missed {
                "Missed call".to_string()
            } else if data.active {
                if data.video {
                    "Video chat started".to_string()
                } else {
                    "Call started".to_string()
                }
            } else if let Some(duration) = data.duration {
                format!("Call ended ({})", format_duration(duration.max(0) as i64))
            } else {
                "Call ended".to_string()
            }
        }
        Action::TodoCompletions(_) => format!("{from} updated the todo list"),
        Action::TodoAppendTasks(_) => format!("{from} added tasks to the list"),
        Action::SuggestedPostApproval(data) => {
            if data.rejected {
                "The post was rejected.".to_string()
            } else if data.balance_too_low {
                "Transaction failed.".to_string()
            } else {
                "Suggested post approved.".to_string()
            }
        }
        Action::SuggestedPostSuccess(_) => {
            format!("{from} received payment for publishing a post")
        }
        Action::SuggestedPostRefund(data) => {
            if data.payer_initiated {
                "User refunded the Stars so that post was deleted.".to_string()
            } else {
                "Admin deleted the post early so that the price was refunded to the user."
                    .to_string()
            }
        }
        Action::GiftTon(data) => format!(
            "{from} sent a gift of {}",
            format_amount(data.amount, &data.currency)
        ),
        Action::SuggestBirthday(_) => format!("{from} suggested a date of birth"),
        Action::StarGiftPurchaseOffer(data) => {
            if data.accepted {
                "Gift purchase offer accepted".to_string()
            } else if data.declined {
                "Gift purchase offer declined".to_string()
            } else {
                "Gift purchase offer proposed".to_string()
            }
        }
        Action::StarGiftPurchaseOfferDeclined(data) => {
            if data.expired {
                "Gift purchase offer expired".to_string()
            } else {
                "Gift purchase offer declined".to_string()
            }
        }
        Action::NewCreatorPending(_) => format!("{from} nominated a new main admin"),
        Action::ChangeCreator(_) => {
            format!("{from} made a member the new main admin of the group")
        }
        Action::NoForwardsToggle(data) => {
            if data.prev_value == data.new_value {
                if data.new_value {
                    "Sharing is disabled in this chat".to_string()
                } else {
                    "Sharing is enabled in this chat".to_string()
                }
            } else if data.new_value {
                if ctx.outgoing {
                    "You disabled sharing in this chat".to_string()
                } else {
                    format!("{from} disabled sharing in this chat")
                }
            } else if ctx.outgoing {
                "You enabled sharing in this chat".to_string()
            } else {
                format!("{from} enabled sharing in this chat")
            }
        }
        Action::NoForwardsRequest(data) => {
            if data.expired {
                "Sharing enable request has expired".to_string()
            } else if ctx.outgoing {
                "You requested to enable sharing in this chat".to_string()
            } else {
                format!("{from} would like to enable sharing in this chat")
            }
        }
        Action::PollAppendAnswer(_) | Action::PollDeleteAnswer(_) => {
            format!("{from} updated the poll")
        }
        Action::ManagedBotCreated(_) => format!("{from} created a bot"),
        Action::ChangeCommunity(data) => {
            if data.community_id.is_some() {
                format!("{from} added this chat to a community")
            } else {
                format!("{from} removed this chat from the community")
            }
        }
        Action::ChatJoinedViaCommunity(_) => {
            format!("{from} joined the group via a community")
        }
        Action::GramTransfer(data) => {
            let amount = format_ton(data.amount);
            let comment = data
                .comment
                .as_deref()
                .map(|comment| format!(": {comment}"))
                .unwrap_or_default();
            if ctx.outgoing {
                format!("You sent {amount}{comment}")
            } else {
                format!("{from} sent you {amount}{comment}")
            }
        }
        Action::WalletTonConnectRequest(data) => {
            if data.accepted {
                "The request from the app was accepted".to_string()
            } else if data.declined {
                "The request from the app was declined".to_string()
            } else if let Some(app) = &data.dapp_name {
                format!("{app} sent a request")
            } else {
                "A connected app sent a request".to_string()
            }
        }
        Action::NoPaidMessagesTokenUsed => {
            if ctx.outgoing {
                "You started a chat via a free messages link".to_string()
            } else {
                format!("{from} started a chat via your free messages link")
            }
        }
        Action::StarGiftOnchainOffer(data) => {
            if data.accepted {
                "Gift offer accepted".to_string()
            } else if data.declined {
                "Gift offer declined".to_string()
            } else if data.cancelled {
                "Gift offer cancelled".to_string()
            } else if data.expired {
                "Gift offer expired".to_string()
            } else {
                "Gift offer updated".to_string()
            }
        }
        Action::BotInvite(_) => format!("{from} invited you to this bot"),
    }
}

fn format_amount(amount: i64, currency: &str) -> String {
    match currency {
        "XTR" | "STARS" => format!("{amount} Stars"),
        "TON" => format!("{amount} Gram"),
        "" => amount.to_string(),
        code => format!("{amount} {code}"),
    }
}

fn format_ton(amount: i64) -> String {
    format!("{amount} Gram")
}

fn format_duration(seconds: i64) -> String {
    let days = seconds / 86_400;
    let hours = seconds / 3_600;
    let minutes = seconds / 60;
    if days > 1 {
        format!("{days} days")
    } else if days == 1 {
        "1 day".to_string()
    } else if hours > 1 {
        format!("{hours} hours")
    } else if hours == 1 {
        "1 hour".to_string()
    } else if minutes > 1 {
        format!("{minutes} minutes")
    } else if minutes == 1 {
        "1 minute".to_string()
    } else if seconds == 1 {
        "1 second".to_string()
    } else {
        format!("{seconds} seconds")
    }
}

fn format_distance(meters: i32) -> String {
    if meters >= 1_000 {
        let km = (meters as f64) / 1_000.0;
        if (km.fract() * 10.0).round() == 0.0 {
            format!("{km:.0} km")
        } else {
            format!("{km:.1} km")
        }
    } else if meters == 1 {
        "1 meter".to_string()
    } else {
        format!("{meters} meters")
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use grammers_client::tl;

    fn action(action: tl::enums::MessageAction) -> tl::enums::MessageAction {
        action
    }

    fn ctx(from: &str, outgoing: bool, broadcast: bool) -> ServiceContext {
        ServiceContext {
            from: from.to_string(),
            outgoing,
            broadcast,
            sender_bare: Some(7),
        }
    }

    #[test]
    fn joined_by_link_uses_human_text_not_debug() {
        let action = action(tl::enums::MessageAction::ChatJoinedByLink(
            tl::types::MessageActionChatJoinedByLink {
                inviter_id: 1087968824,
            },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &action),
            "Alice joined the group via invite link"
        );
        assert_eq!(
            render_action(&ctx("You", true, false), &action),
            "You joined the group via invite link"
        );
    }

    #[test]
    fn group_actions_match_tdesktop_wording() {
        let create = action(tl::enums::MessageAction::ChatCreate(
            tl::types::MessageActionChatCreate {
                title: "Rust".into(),
                users: vec![7],
            },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &create),
            "Alice created the group «Rust»"
        );
        let title = action(tl::enums::MessageAction::ChatEditTitle(
            tl::types::MessageActionChatEditTitle {
                title: "New Name".into(),
            },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &title),
            "Alice changed group name to «New Name»"
        );
        assert_eq!(
            render_action(&ctx("Alice", false, true), &title),
            "Channel name was changed to «New Name»"
        );
        let add_self = action(tl::enums::MessageAction::ChatAddUser(
            tl::types::MessageActionChatAddUser { users: vec![7] },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &add_self),
            "Alice joined the group"
        );
        let add_many = action(tl::enums::MessageAction::ChatAddUser(
            tl::types::MessageActionChatAddUser {
                users: vec![8, 9, 10],
            },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &add_many),
            "Alice added 3 members"
        );
        let left = action(tl::enums::MessageAction::ChatDeleteUser(
            tl::types::MessageActionChatDeleteUser { user_id: 7 },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &left),
            "Alice left the group"
        );
    }

    #[test]
    fn topic_and_forwards_actions_are_readable() {
        let topic = action(tl::enums::MessageAction::TopicCreate(
            tl::types::MessageActionTopicCreate {
                title_missing: false,
                title: "Release".into(),
                icon_color: 0,
                icon_emoji_id: None,
            },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &topic),
            "The topic \"Release\" was created"
        );
        let toggle = action(tl::enums::MessageAction::NoForwardsToggle(
            tl::types::MessageActionNoForwardsToggle {
                prev_value: false,
                new_value: true,
            },
        ));
        assert_eq!(
            render_action(&ctx("Alice", false, false), &toggle),
            "Alice disabled sharing in this chat"
        );
    }

    #[test]
    fn durations_and_distances_are_formatted() {
        assert_eq!(format_duration(45), "45 seconds");
        assert_eq!(format_duration(300), "5 minutes");
        assert_eq!(format_duration(7_200), "2 hours");
        assert_eq!(format_distance(950), "950 meters");
        assert_eq!(format_distance(1_500), "1.5 km");
    }
}
