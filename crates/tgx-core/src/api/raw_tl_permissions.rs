//! Normalize Telegram channel/group posting restrictions for composer gating.
//!
//! This mirrors Telegram Desktop's `Data::CanSendAnyOf` rules:
//! - broadcast channels only allow creators or admins with `post_messages`;
//! - megagroups require membership (or a public link without `join_to_send`),
//!   then admins or members not restricted from sending;
//! - basic groups require membership and respect `default_banned_rights`.

use grammers_client::tl;

use crate::model::{ChatSendPermissions, PeerMembership};

fn admin_rights(raw: Option<&tl::enums::ChatAdminRights>) -> Option<&tl::types::ChatAdminRights> {
    raw.map(|rights| {
        let tl::enums::ChatAdminRights::Rights(rights) = rights;
        rights
    })
}

fn banned_rights(
    raw: Option<&tl::enums::ChatBannedRights>,
) -> Option<&tl::types::ChatBannedRights> {
    raw.map(|rights| {
        let tl::enums::ChatBannedRights::Rights(rights) = rights;
        rights
    })
}

fn admin_has_any(rights: &tl::types::ChatAdminRights) -> bool {
    rights.change_info
        || rights.post_messages
        || rights.edit_messages
        || rights.delete_messages
        || rights.ban_users
        || rights.invite_users
        || rights.pin_messages
        || rights.add_admins
        || rights.anonymous
        || rights.manage_call
        || rights.other
        || rights.manage_topics
        || rights.post_stories
        || rights.edit_stories
        || rights.delete_stories
        || rights.manage_direct_messages
        || rights.manage_ranks
        || rights.manage_linked_peers
        || rights.manage_welcome_messages
}

fn can_send_text_with(rights: Option<&tl::types::ChatBannedRights>) -> bool {
    rights.is_none_or(|rights| !rights.send_messages && !rights.send_plain)
}

fn can_send_media_with(rights: Option<&tl::types::ChatBannedRights>) -> bool {
    rights.is_none_or(|rights| !rights.send_messages && !rights.send_media && !rights.send_docs)
}

struct ChannelPostingContext<'a> {
    broadcast: bool,
    creator: bool,
    left: bool,
    has_link: bool,
    join_to_send: bool,
    in_news: bool,
    join_request: bool,
    admin: Option<&'a tl::types::ChatAdminRights>,
    banned: Option<&'a tl::types::ChatBannedRights>,
    default_banned: Option<&'a tl::types::ChatBannedRights>,
}

fn channel_permissions(context: ChannelPostingContext<'_>) -> ChatSendPermissions {
    let membership = PeerMembership {
        joined: !context.left || context.creator,
        in_news: context.in_news,
        join_request: context.join_request,
    };
    let allowed = !context.left || (context.has_link && !context.join_to_send);
    let mut permissions = if !allowed {
        ChatSendPermissions::none()
    } else {
        let can_post_messages =
            context.creator || context.admin.is_some_and(|rights| rights.post_messages);
        if context.broadcast {
            if can_post_messages {
                ChatSendPermissions::allow_all()
            } else {
                ChatSendPermissions::none()
            }
        } else if can_post_messages || context.admin.is_some_and(admin_has_any) {
            ChatSendPermissions::allow_all()
        } else {
            ChatSendPermissions {
                can_send_text: can_send_text_with(context.banned)
                    && can_send_text_with(context.default_banned),
                can_send_media: can_send_media_with(context.banned)
                    && can_send_media_with(context.default_banned),
                ..Default::default()
            }
        }
    };
    permissions.membership = membership;
    permissions
}

/// Posting rights for a broadcast channel or megagroup (`tl::types::Channel`).
pub fn channel_send_permissions(raw: &tl::types::Channel) -> ChatSendPermissions {
    channel_permissions(ChannelPostingContext {
        broadcast: raw.broadcast,
        creator: raw.creator,
        left: raw.left,
        has_link: raw.has_link,
        join_to_send: raw.join_to_send,
        in_news: raw.in_news,
        join_request: raw.join_request,
        admin: admin_rights(raw.admin_rights.as_ref()),
        banned: banned_rights(raw.banned_rights.as_ref()),
        default_banned: banned_rights(raw.default_banned_rights.as_ref()),
    })
}

/// Posting rights for any TL chat variant (basic group, megagroup, channel,
/// or forbidden/left chat).
pub fn chat_send_permissions(raw: &tl::enums::Chat) -> ChatSendPermissions {
    match raw {
        tl::enums::Chat::Chat(chat) => {
            let membership = PeerMembership {
                joined: !chat.left && !chat.deactivated,
                in_news: false,
                join_request: false,
            };
            if chat.left || chat.deactivated {
                let mut permissions = ChatSendPermissions::none();
                permissions.membership = membership;
                return permissions;
            }
            let admin = admin_rights(chat.admin_rights.as_ref());
            let mut permissions = if chat.creator || admin.is_some_and(admin_has_any) {
                ChatSendPermissions::allow_all()
            } else {
                let default_banned = banned_rights(chat.default_banned_rights.as_ref());
                ChatSendPermissions {
                    can_send_text: can_send_text_with(default_banned),
                    can_send_media: can_send_media_with(default_banned),
                    ..Default::default()
                }
            };
            permissions.membership = membership;
            permissions
        }
        tl::enums::Chat::Channel(channel) => channel_send_permissions(channel),
        tl::enums::Chat::Empty(_)
        | tl::enums::Chat::Forbidden(_)
        | tl::enums::Chat::ChannelForbidden(_)
        | tl::enums::Chat::Community(_)
        | tl::enums::Chat::CommunityForbidden(_) => {
            let mut permissions = ChatSendPermissions::none();
            permissions.membership.joined = false;
            permissions
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn channel(broadcast: bool) -> tl::types::Channel {
        tl::types::Channel {
            creator: false,
            left: false,
            broadcast,
            verified: false,
            megagroup: !broadcast,
            restricted: false,
            signatures: false,
            min: false,
            scam: false,
            has_link: false,
            has_geo: false,
            slowmode_enabled: false,
            call_active: false,
            call_not_empty: false,
            fake: false,
            gigagroup: false,
            noforwards: false,
            join_to_send: false,
            join_request: false,
            forum: false,
            stories_hidden: false,
            stories_hidden_min: false,
            stories_unavailable: false,
            signature_profiles: false,
            autotranslation: false,
            broadcast_messages_allowed: false,
            monoforum: false,
            forum_tabs: false,
            in_news: false,
            forum_sidebar: false,
            id: 1,
            access_hash: None,
            title: "Test".into(),
            username: None,
            photo: tl::enums::ChatPhoto::Empty,
            date: 0,
            restriction_reason: None,
            admin_rights: None,
            banned_rights: None,
            default_banned_rights: None,
            participants_count: None,
            usernames: None,
            stories_max_id: None,
            color: None,
            profile_color: None,
            emoji_status: None,
            level: None,
            subscription_until_date: None,
            bot_verification_icon: None,
            send_paid_messages_stars: None,
            linked_monoforum_id: None,
            linked_community_id: None,
            pinned_msg_id: None,
        }
    }

    fn admin(post_messages: bool) -> tl::enums::ChatAdminRights {
        tl::enums::ChatAdminRights::Rights(tl::types::ChatAdminRights {
            change_info: false,
            post_messages,
            edit_messages: false,
            delete_messages: true,
            ban_users: false,
            invite_users: false,
            pin_messages: false,
            add_admins: false,
            anonymous: false,
            manage_call: false,
            other: false,
            manage_topics: false,
            post_stories: false,
            edit_stories: false,
            delete_stories: false,
            manage_direct_messages: false,
            manage_ranks: false,
            manage_linked_peers: false,
            manage_welcome_messages: false,
        })
    }

    fn banned(
        send_messages: bool,
        send_media: bool,
        send_docs: bool,
        send_plain: bool,
    ) -> tl::enums::ChatBannedRights {
        tl::enums::ChatBannedRights::Rights(tl::types::ChatBannedRights {
            view_messages: false,
            send_messages,
            send_media,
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
            send_docs,
            send_plain,
            edit_rank: false,
            send_reactions: false,
            manage_linked_peers: false,
            until_date: 0,
        })
    }

    #[test]
    fn broadcast_channel_requires_post_rights() {
        let mut raw = channel(true);
        assert_eq!(channel_send_permissions(&raw), ChatSendPermissions::none());

        raw.creator = true;
        assert_eq!(
            channel_send_permissions(&raw),
            ChatSendPermissions::allow_all()
        );

        raw.creator = false;
        raw.admin_rights = Some(admin(true));
        assert_eq!(
            channel_send_permissions(&raw),
            ChatSendPermissions::allow_all()
        );

        raw.admin_rights = Some(admin(false));
        assert_eq!(channel_send_permissions(&raw), ChatSendPermissions::none());
    }

    #[test]
    fn megagroup_allows_public_linked_non_member_unless_join_to_send() {
        let mut raw = channel(false);
        raw.left = true;
        raw.has_link = true;
        let mut expected = ChatSendPermissions::allow_all();
        expected.membership.joined = false;
        assert_eq!(channel_send_permissions(&raw), expected);

        raw.join_to_send = true;
        let mut expected = ChatSendPermissions::none();
        expected.membership.joined = false;
        assert_eq!(channel_send_permissions(&raw), expected);

        raw.in_news = true;
        raw.join_request = true;
        assert_eq!(
            channel_send_permissions(&raw).membership,
            PeerMembership {
                joined: false,
                in_news: true,
                join_request: true,
            }
        );
    }

    #[test]
    fn megagroup_respects_restrictions_and_admin_rights() {
        let mut raw = channel(false);
        raw.default_banned_rights = Some(banned(false, false, false, true));
        assert_eq!(
            channel_send_permissions(&raw),
            ChatSendPermissions {
                can_send_text: false,
                can_send_media: true,
                ..Default::default()
            }
        );

        raw.banned_rights = Some(banned(false, false, true, true));
        assert_eq!(channel_send_permissions(&raw), ChatSendPermissions::none());

        raw.admin_rights = Some(admin(false));
        assert_eq!(
            channel_send_permissions(&raw),
            ChatSendPermissions::allow_all()
        );
    }

    #[test]
    fn basic_group_checks_membership_and_default_restrictions() {
        let mut chat = tl::types::Chat {
            creator: false,
            left: false,
            deactivated: false,
            call_active: false,
            call_not_empty: false,
            noforwards: false,
            id: 2,
            title: "Group".into(),
            photo: tl::enums::ChatPhoto::Empty,
            participants_count: 3,
            date: 0,
            version: 0,
            migrated_to: None,
            admin_rights: None,
            default_banned_rights: Some(banned(false, false, false, true)),
        };
        assert_eq!(
            chat_send_permissions(&tl::enums::Chat::Chat(chat.clone())),
            ChatSendPermissions {
                can_send_text: false,
                can_send_media: true,
                ..Default::default()
            }
        );

        chat.creator = true;
        assert_eq!(
            chat_send_permissions(&tl::enums::Chat::Chat(chat.clone())),
            ChatSendPermissions::allow_all()
        );

        chat.creator = false;
        chat.left = true;
        let mut expected = ChatSendPermissions::none();
        expected.membership.joined = false;
        assert_eq!(
            chat_send_permissions(&tl::enums::Chat::Chat(chat)),
            expected
        );
    }
}
