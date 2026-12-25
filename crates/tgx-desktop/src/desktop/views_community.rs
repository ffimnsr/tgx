//! Desktop views for reactions, contacts management, invite links, group
//! creation, chat administration, and statistics (TD-404, TD-416, TD-417).

use iced::widget::{button, column, container, row, space, text, text_input, Column, Row};
use iced::{Alignment, Element, Fill, Padding};

use tgx_core::model::{
    ChatMember, ChatMemberRole, ChatStatistics, InviteInfo, MessageId, MessageReaction, Peer,
    PeerId,
};
use tgx_desktop::chat_list::{avatar_color, avatar_initials};
use tgx_desktop::community::CommunityState;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::Message;

pub fn reaction_chips<'a>(
    message_id: MessageId,
    reactions: &'a [MessageReaction],
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    if message_id.0 <= 0 {
        return space().into();
    }
    let community = &app.main.community;
    let open = community.is_reaction_picker_open(message_id);
    if reactions.is_empty() && !open {
        return space().into();
    }
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let mut chips = Row::new().spacing(4.0).align_y(Alignment::Center);
    for entry in reactions {
        let label = format!("{} {}", entry.reaction.label(), entry.count);
        let tint = if entry.chosen { accent } else { secondary };
        let reaction = entry.reaction.clone();
        chips = chips.push(
            button(text(label).size(12).color(tint))
                .on_press(Message::SendReaction(message_id, reaction))
                .padding(Padding::from([2.0, 7.0]))
                .style(move |_, status| style::bubble_chip_button(&palette, entry.chosen, status)),
        );
    }
    let add_tint = if open {
        accent
    } else {
        iced::Color {
            a: 0.45,
            ..secondary
        }
    };
    chips = chips.push(
        button(text("＋").size(11).color(add_tint))
            .on_press(if open {
                Message::CloseReactionPicker
            } else {
                Message::OpenReactionPicker(message_id)
            })
            .padding(Padding::from([1.0, 5.0]))
            .style(move |_, status| style_ui::subtle_reaction_add(&palette, open, status)),
    );
    chips.into()
}

pub fn reaction_picker<'a>(
    message_id: MessageId,
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    if message_id.0 <= 0 || !app.main.community.is_reaction_picker_open(message_id) {
        return None;
    }
    let community = &app.main.community;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let mut choices = Row::new().spacing(2.0).align_y(Alignment::Center);
    for reaction in community.reaction_choices().into_iter().take(12) {
        let label = reaction.label();
        choices = choices.push(
            button(text(label).size(15).color(primary))
                .on_press(Message::PickReaction(message_id, reaction))
                .padding(Padding::from([2.0, 6.0]))
                .style(move |_, status| style::bubble_chip_button(&palette, false, status)),
        );
    }
    let mut col = Column::new().spacing(4.0).push(choices);
    if community.reactions_error {
        col = col.push(
            text("Could not load available reactions; showing defaults")
                .size(10)
                .color(secondary),
        );
    }
    Some(col.into())
}

pub fn contacts_section<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let community = &app.main.community;

    let mut col = Column::new()
        .spacing(12.0)
        .padding(Padding::from([16.0, 18.0]))
        .width(Fill);

    // Header
    col = col.push(
        row![
            text("Contacts")
                .size(15)
                .font(style::font_semibold())
                .color(primary),
            space().width(Fill),
            button(text("Refresh").size(12).color(accent))
                .on_press(Message::ContactsRefresh)
                .padding(Padding::from([4.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    );
    if community.contacts_loading || community.blocked_loading {
        col = col.push(text("Loading contacts…").size(12).color(secondary));
    }
    if community.contacts_error {
        col = col.push(
            text("Could not load contacts.")
                .size(12)
                .color(style::color(palette.colors.status_error)),
        );
    }

    // Search
    col = col.push(
        row![
            text_input("Search contacts or username", &community.contacts_query)
                .on_input(Message::ContactsQuery)
                .on_submit(Message::ContactsSearchSubmit)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(text("Search").size(12).color(accent))
                .on_press(Message::ContactsSearchSubmit)
                .padding(Padding::from([5.0, 10.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
            if community.contacts_search_results.is_some() {
                Element::from(
                    button(text("Clear").size(12).color(secondary))
                        .on_press(Message::ContactsSearchClear)
                        .padding(Padding::from([5.0, 10.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                )
            } else {
                Element::from(space())
            },
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );

    if community.contacts_search_loading {
        col = col.push(text("Searching…").size(12).color(secondary));
    }

    if let Some(results) = &community.contacts_search_results {
        col = col.push(section_caption("SEARCH RESULTS", palette));
        if results.is_empty() {
            col = col.push(text("No matching peers.").size(12).color(secondary));
        } else {
            for peer in results.iter().take(30) {
                col = col.push(contact_row(peer, true, community, palette));
            }
        }
        col = col.push(style::divider_h(palette));
    }

    // Contacts list
    col = col.push(section_caption("MY CONTACTS", palette));
    if community.contacts.is_empty() && !community.contacts_loading {
        col = col.push(text("No contacts loaded yet.").size(12).color(secondary));
    }
    for peer in community.contacts.iter().take(100) {
        col = col.push(contact_row(peer, false, community, palette));
    }

    // Add contact form
    col = col.push(style::divider_h(palette));
    col = col.push(section_caption("ADD CONTACT", palette));
    col = col.push(
        row![
            text_input("Username", &community.add_username)
                .on_input(Message::ContactsAddUsername)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            text_input("Phone", &community.add_phone)
                .on_input(Message::ContactsAddPhone)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
        ]
        .spacing(6.0)
        .width(Fill),
    );
    col = col.push(
        row![
            text_input("First name", &community.add_first_name)
                .on_input(Message::ContactsAddFirstName)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            text_input("Last name", &community.add_last_name)
                .on_input(Message::ContactsAddLastName)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(text("Add").size(12).color(accent))
                .on_press(Message::ContactsAddSubmit)
                .padding(Padding::from([6.0, 12.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );

    // Blocked peers
    col = col.push(style::divider_h(palette));
    col = col.push(
        row![
            section_caption("BLOCKED PEERS", palette),
            space().width(Fill),
            button(text("Refresh").size(11).color(accent))
                .on_press(Message::BlockedRefresh)
                .padding(Padding::from([2.0, 6.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    );
    if community.blocked_error {
        col = col.push(
            text("Could not load blocked peers.")
                .size(12)
                .color(secondary),
        );
    }
    if community.blocked.is_empty() {
        col = col.push(text("No blocked peers.").size(12).color(secondary));
    }
    for peer in community.blocked.iter().take(50) {
        let peer_id = peer.id;
        col = col.push(
            row![
                text(style::truncate_line(&peer_name(peer), 28))
                    .size(13)
                    .color(primary),
                space().width(Fill),
                button(text("Unblock").size(11).color(accent))
                    .on_press(Message::ContactUnblock(peer_id))
                    .padding(Padding::from([3.0, 8.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        );
    }

    // New group
    col = col.push(style::divider_h(palette));
    col = col.push(section_caption("NEW GROUP", palette));
    col = col.push(
        row![
            text_input("Group title", &community.group_title)
                .on_input(Message::GroupTitleInput)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(text("Create").size(12).color(accent))
                .on_press(Message::GroupCreate)
                .padding(Padding::from([6.0, 12.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );
    if community.group_creating {
        col = col.push(text("Creating group…").size(12).color(secondary));
    }
    if community.group_error {
        col = col.push(
            text("Could not create the group.")
                .size(12)
                .color(style::color(palette.colors.status_error)),
        );
    }
    if let Some(created) = &community.created_group {
        col = col.push(
            text(format!("Created group: {}", peer_name(created)))
                .size(12)
                .color(accent),
        );
    }
    if community.contacts.is_empty() {
        col = col.push(
            text("Load contacts to pick group members.")
                .size(12)
                .color(secondary),
        );
    }
    for peer in community.contacts.iter().take(40) {
        let selected = community.is_group_member(peer.id);
        let peer_id = peer.id;
        col = col.push(
            button(
                row![
                    text(style::truncate_line(&peer_name(peer), 30))
                        .size(12)
                        .color(if selected { accent } else { primary }),
                    space().width(Fill),
                    text(if selected { "Selected" } else { "Add" })
                        .size(11)
                        .color(if selected { accent } else { secondary }),
                ]
                .width(Fill)
                .align_y(Alignment::Center),
            )
            .on_press(Message::GroupToggleMember(peer_id))
            .padding(Padding::from([4.0, 6.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, selected, status)),
        );
    }

    // Invite links
    col = col.push(style::divider_h(palette));
    col = col.push(section_caption("INVITE LINK", palette));
    col = col.push(
        row![
            text_input("https://t.me/+…", &community.invite_input)
                .on_input(Message::InviteLinkInput)
                .on_submit(Message::InviteLinkCheck)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(text("Check").size(12).color(accent))
                .on_press(Message::InviteLinkCheck)
                .padding(Padding::from([6.0, 10.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
            button(text("Join").size(12).color(accent))
                .on_press(Message::InviteLinkJoin)
                .padding(Padding::from([6.0, 10.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );
    if community.invite_checking {
        col = col.push(text("Checking invite link…").size(12).color(secondary));
    }
    if community.invite_joining {
        col = col.push(text("Joining chat…").size(12).color(secondary));
    }
    if community.invite_error {
        col = col.push(
            text("Invite link action failed.")
                .size(12)
                .color(style::color(palette.colors.status_error)),
        );
    }
    if let Some(info) = &community.invite_result {
        col = col.push(invite_info_view(info, palette));
    }

    col.into()
}

fn contact_row<'a>(
    peer: &'a Peer,
    from_search: bool,
    community: &'a CommunityState,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let peer_id = peer.id;
    let username = peer.username.clone();
    let is_blocked = community
        .blocked
        .iter()
        .any(|blocked| blocked.id == peer_id);
    let mut actions = Row::new().spacing(4.0).align_y(Alignment::Center);
    if from_search {
        actions = actions.push(
            button(text("Add").size(11).color(accent))
                .on_press(Message::ContactAdd(peer_id))
                .padding(Padding::from([3.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    } else {
        actions = actions.push(
            button(text("Delete").size(11).color(secondary))
                .on_press(Message::ContactDelete(peer_id))
                .padding(Padding::from([3.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    if is_blocked {
        actions = actions.push(
            button(text("Unblock").size(11).color(accent))
                .on_press(Message::ContactUnblock(peer_id))
                .padding(Padding::from([3.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    } else {
        actions = actions.push(
            button(text("Block").size(11).color(secondary))
                .on_press(Message::ContactBlock(peer_id))
                .padding(Padding::from([3.0, 8.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        );
    }
    container(
        row![
            column![
                text(style::truncate_line(&peer_name(peer), 28))
                    .size(13)
                    .font(style::font_medium())
                    .color(primary),
                text(match username {
                    Some(username) => format!("@{username}"),
                    None => peer.phone.clone().unwrap_or_default(),
                })
                .size(11)
                .color(secondary),
            ]
            .spacing(1.0),
            space().width(Fill),
            actions,
        ]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([5.0, 4.0]))
    .width(Fill)
    .into()
}

fn peer_name(peer: &Peer) -> String {
    if !peer.display_name.trim().is_empty() {
        return peer.display_name.clone();
    }
    if let Some(username) = &peer.username {
        return format!("@{username}");
    }
    format!("Peer {}", peer.id.0)
}

fn section_caption<'a>(label: &'a str, palette: ThemePalette) -> Element<'a, Message> {
    text(label)
        .size(11)
        .font(style::font_semibold())
        .color(style::color(palette.colors.text_secondary))
        .into()
}

fn invite_info_view<'a>(info: &InviteInfo, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let mut col = Column::new().spacing(3.0).width(Fill);
    col = col.push(
        text(if info.title.trim().is_empty() {
            "Invite preview".to_string()
        } else {
            info.title.clone()
        })
        .size(13)
        .font(style::font_medium())
        .color(primary),
    );
    if let Some(about) = &info.about {
        if !about.trim().is_empty() {
            col = col.push(
                text(style::truncate_line(about, 120))
                    .size(12)
                    .color(secondary),
            );
        }
    }
    if let Some(count) = info.member_count {
        col = col.push(text(format!("{count} members")).size(11).color(secondary));
    }
    if info.already_member {
        col = col.push(text("Already a member").size(11).color(primary));
    }
    if info.request_needed {
        col = col.push(text("Join request required").size(11).color(secondary));
    }
    container(col)
        .padding(Padding::from([8.0, 10.0]))
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

pub fn admin_members_tab<'a>(
    app: &'a App,
    peer_id: PeerId,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let community = &app.main.community;

    let mut col = Column::new()
        .spacing(8.0)
        .padding(Padding::from([12.0, 14.0]))
        .width(Fill);

    let admin = community
        .admin
        .as_ref()
        .filter(|info| info.peer_id == peer_id);
    if community.admin_loading && admin.is_none() {
        return col
            .push(text("Loading members…").size(12).color(secondary))
            .into();
    }
    if community.admin_error && admin.is_none() {
        return col
            .push(
                row![
                    text("Could not load chat administration.")
                        .size(12)
                        .color(style::color(palette.colors.status_error)),
                    space().width(Fill),
                    button(text("Retry").size(12).color(accent))
                        .on_press(Message::AdminRetry)
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .into();
    }
    let Some(info) = admin else {
        return col
            .push(
                row![
                    text("No administration info.").size(12).color(secondary),
                    space().width(Fill),
                    button(text("Load").size(12).color(accent))
                        .on_press(Message::AdminRetry)
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .into();
    };

    if community.admin_error {
        col = col.push(
            text("Last action failed.")
                .size(11)
                .color(style::color(palette.colors.status_error)),
        );
    }

    // Title editing
    col = col.push(section_caption("CHAT TITLE", palette));
    col = col.push(
        row![
            text_input("Title", &community.admin_title)
                .on_input(Message::AdminTitleInput)
                .padding(Padding::from([6.0, 8.0]))
                .size(12)
                .style(move |_, status| style::composer_input(&palette, status))
                .width(Fill),
            button(text("Save").size(12).color(accent))
                .on_press(Message::AdminSaveTitle)
                .padding(Padding::from([6.0, 10.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(6.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );
    if let Some(about) = &info.about {
        if !about.trim().is_empty() {
            col = col.push(
                text(style::truncate_line(about, 220))
                    .size(12)
                    .color(secondary),
            );
        }
    }
    if let Some(count) = info.member_count {
        col = col.push(text(format!("{count} members")).size(12).color(secondary));
    }

    col = col.push(
        button(text("Export Invite Link").size(11))
            .on_press(Message::AdminExportInvite)
            .padding(Padding::from([6.0, 10.0]))
            .width(Fill)
            .style(move |_, status| style::outline_button(&palette, status)),
    );
    if community.exported_loading {
        col = col.push(text("Exporting link…").size(11).color(secondary));
    }
    if let Some((exported_peer, link)) = &community.exported_invite {
        if *exported_peer == peer_id && !link.link.is_empty() {
            col = col.push(
                text_input("Invite link", &link.link)
                    .padding(Padding::from([5.0, 8.0]))
                    .size(11)
                    .style(move |_, status| style::composer_input(&palette, status)),
            );
        }
    }
    col = col.push(
        button(
            row![
                icon(
                    Icon::Logout,
                    16.0,
                    style::color(palette.colors.status_error)
                ),
                text("Leave Chat")
                    .size(13)
                    .font(style::font_medium())
                    .color(style::color(palette.colors.status_error)),
                space().width(Fill),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .on_press(Message::AdminLeave)
        .padding(Padding::from([8.0, 10.0]))
        .width(Fill)
        .style(move |_, status| style_ui::info_danger_row(&palette, status)),
    );

    // Members list
    col = col.push(style::divider_h(palette));
    col = col.push(section_caption("MEMBERS", palette));
    if info.members.is_empty() {
        col = col.push(text("No participants loaded.").size(12).color(secondary));
    }
    for member in info.members.iter().take(100) {
        col = col.push(member_row(member, palette));
    }

    // Invite from contacts
    col = col.push(style::divider_h(palette));
    col = col.push(
        row![
            section_caption("INVITE FROM CONTACTS", palette),
            space().width(Fill),
            button(text("Load Contacts").size(11).color(accent))
                .on_press(Message::ContactsRefresh)
                .padding(Padding::from([2.0, 6.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    );
    let member_ids: Vec<PeerId> = info.members.iter().map(|member| member.user.id).collect();
    let mut invited_any = false;
    for peer in community.contacts.iter().take(40) {
        if member_ids.contains(&peer.id) {
            continue;
        }
        invited_any = true;
        let peer_id = peer.id;
        col = col.push(
            row![
                text(style::truncate_line(&peer_name(peer), 24))
                    .size(12)
                    .color(primary),
                space().width(Fill),
                button(text("Invite").size(11).color(accent))
                    .on_press(Message::AdminInvite(peer_id))
                    .padding(Padding::from([3.0, 8.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center)
            .width(Fill),
        );
    }
    if !invited_any {
        col = col.push(
            text("Load contacts to invite members.")
                .size(11)
                .color(secondary),
        );
    }

    col.into()
}

fn member_row<'a>(member: &'a ChatMember, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let member_id = member.user.id;
    let role_label = match member.role {
        ChatMemberRole::Owner => "Owner",
        ChatMemberRole::Administrator => "Admin",
        ChatMemberRole::Banned => "Banned",
        ChatMemberRole::Member => "Member",
    };
    let mut actions = Row::new().spacing(4.0).align_y(Alignment::Center);
    match member.role {
        ChatMemberRole::Member => {
            actions = actions
                .push(
                    button(text("Promote").size(10).color(accent))
                        .on_press(Message::AdminPromote(member_id))
                        .padding(Padding::from([3.0, 6.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                )
                .push(
                    button(text("Ban").size(10))
                        .on_press(Message::AdminBan(member_id))
                        .padding(Padding::from([3.0, 6.0]))
                        .style(move |_, status| style::danger_button(&palette, status)),
                );
        }
        ChatMemberRole::Administrator => {
            actions = actions
                .push(
                    button(text("Demote").size(10).color(secondary))
                        .on_press(Message::AdminDemote(member_id))
                        .padding(Padding::from([3.0, 6.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                )
                .push(
                    button(text("Ban").size(10))
                        .on_press(Message::AdminBan(member_id))
                        .padding(Padding::from([3.0, 6.0]))
                        .style(move |_, status| style::danger_button(&palette, status)),
                );
        }
        ChatMemberRole::Banned => {
            actions = actions.push(
                button(text("Unban").size(10).color(accent))
                    .on_press(Message::AdminUnban(member_id))
                    .padding(Padding::from([3.0, 6.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
            );
        }
        ChatMemberRole::Owner => {}
    }
    let name = peer_name(&member.user);
    let rank = member.rank.clone().unwrap_or_default();
    let avatar = style::avatar_widget(
        member.user.avatar_ref.as_deref(),
        avatar_initials(&name),
        avatar_color(member.user.id),
        34.0,
        12,
    );
    container(
        row![
            avatar,
            column![
                text(style::truncate_width(&name, 128.0, 12.5))
                    .size(12)
                    .font(style::font_semibold())
                    .color(primary),
                text(if rank.is_empty() {
                    role_label.to_string()
                } else {
                    format!("{role_label} · {rank}")
                })
                .size(11)
                .color(secondary),
            ]
            .spacing(1.0)
            .width(Fill),
            actions,
        ]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([5.0, 2.0]))
    .width(Fill)
    .into()
}

pub fn admin_stats_tab<'a>(
    app: &'a App,
    peer_id: PeerId,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let primary = style::color(palette.colors.text_primary);
    let accent = style::color(palette.colors.accent);
    let community = &app.main.community;
    let mut col = Column::new()
        .spacing(8.0)
        .padding(Padding::from([12.0, 14.0]))
        .width(Fill);
    if community.stats_loading {
        return col
            .push(text("Loading statistics…").size(12).color(secondary))
            .into();
    }
    if community.stats_error {
        return col
            .push(
                row![
                    text("Could not load statistics.")
                        .size(12)
                        .color(style::color(palette.colors.status_error)),
                    space().width(Fill),
                    button(text("Retry").size(12).color(accent))
                        .on_press(Message::StatsRetry)
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .into();
    }
    let Some(stats) = community
        .stats
        .as_ref()
        .filter(|stats| stats.peer_id == peer_id)
    else {
        return col
            .push(
                row![
                    text("No statistics loaded.").size(12).color(secondary),
                    space().width(Fill),
                    button(text("Load").size(12).color(accent))
                        .on_press(Message::StatsRetry)
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .into();
    };
    col = col.push(statistics_view(stats, palette));
    let _ = (primary, accent);
    col.into()
}

fn statistics_view<'a>(stats: &'a ChatStatistics, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut col = Column::new().spacing(6.0).width(Fill);
    if let Some(period) = &stats.period {
        col = col.push(text(format!("Period: {period}")).size(11).color(secondary));
    }
    for metric in &stats.metrics {
        let mut detail = metric.current.clone();
        if let Some(previous) = &metric.previous {
            detail.push_str(&format!("  (prev {previous})"));
        }
        col = col.push(
            row![
                text(metric.label.clone()).size(12).color(secondary),
                space().width(Fill),
                text(detail).size(12).color(primary),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center)
            .width(Fill),
        );
    }
    if !stats.top_entries.is_empty() {
        col = col.push(style::divider_h(palette));
        col = col.push(
            text("Top")
                .size(11)
                .font(style::font_semibold())
                .color(accent),
        );
        for entry in stats.top_entries.iter().take(20) {
            col = col.push(
                column![
                    text(style::truncate_line(&entry.title, 30))
                        .size(12)
                        .color(primary),
                    text(style::truncate_line(&entry.detail, 40))
                        .size(10)
                        .color(secondary),
                ]
                .spacing(1.0),
            );
        }
    }
    col.into()
}
