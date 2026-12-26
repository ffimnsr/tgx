//! Telegram Desktop Right Info Panel: clean overview with large avatar,
//! comma-formatted member/subscriber count, elevated action tiles, recessed
//! section bands, link/description metadata, shared media counters, inline
//! members preview, and back-navigable subpages.

use iced::widget::{button, column, container, row, scrollable, space, text, Column, Row};
use iced::{Alignment, Element, Fill, Length, Padding};

use tgx_core::model::{ChatFullInfo, ChatMember, ChatMemberRole, Peer, PeerId, PeerKind};
use tgx_desktop::chat_list::{avatar_color, avatar_initials};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::layout::InfoPanelPlacement;
use tgx_desktop::message_list::ChatStatus;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_info_shared;
use super::{Desktop, InfoTab, Message};

pub(super) const INFO_SUBPAGE_SCROLL_ID: &str = "tgx-info-subpage";

pub(super) fn scroll_to_top() -> iced::Task<Message> {
    iced::widget::operation::scroll_to(
        iced::widget::Id::new(INFO_SUBPAGE_SCROLL_ID),
        iced::widget::scrollable::AbsoluteOffset {
            x: None,
            y: Some(0.0),
        },
    )
}

pub fn info_panel<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let active_tab = resolve_active_tab(state, app);
    let is_overview = active_tab == InfoTab::Overview || app.main.chat_pane.peer_id.is_none();

    let header: Element<'_, Message> = if is_overview {
        container(
            row![
                space().width(Fill),
                button(icon(Icon::Close, 18.0, secondary))
                    .on_press(Message::CloseInfoPanel)
                    .padding(7.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            ]
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .padding(Padding {
            top: 6.0,
            right: 10.0,
            bottom: 0.0,
            left: 10.0,
        })
        .width(Fill)
        .into()
    } else {
        let title = match active_tab {
            InfoTab::Media => "Photos",
            InfoTab::Videos => "Videos",
            InfoTab::Files => "Files",
            InfoTab::Links => "Shared Links",
            InfoTab::Members => "Members",
            InfoTab::Stats => "Statistics",
            InfoTab::Overview => "Chat Info",
        };
        column![
            container(
                row![
                    button(icon(Icon::Back, 18.0, secondary))
                        .on_press(Message::SelectInfoTab(InfoTab::Overview))
                        .padding(7.0)
                        .style(move |_, status| style::icon_button(&palette, status)),
                    text(title)
                        .size(15)
                        .font(style::font_semibold())
                        .color(primary),
                    space().width(Fill),
                    button(icon(Icon::Close, 18.0, secondary))
                        .on_press(Message::CloseInfoPanel)
                        .padding(7.0)
                        .style(move |_, status| style::icon_button(&palette, status)),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .padding(Padding::from([0.0, 10.0]))
            .center_y(Length::Fixed(style::HEADER_HEIGHT))
            .width(Fill),
            style::divider_h(palette),
        ]
        .width(Fill)
        .into()
    };

    let body: Element<'_, Message> = if let Some(peer_id) = app.main.chat_pane.peer_id {
        let peer = app.main.chat_list.peer(peer_id);
        let is_group = peer.is_some_and(|p| {
            matches!(
                p.kind,
                PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
            )
        });
        let has_stats =
            peer.is_some_and(|p| matches!(p.kind, PeerKind::Supergroup | PeerKind::Channel));

        if active_tab == InfoTab::Overview {
            overview_body(app, peer_id, peer, is_group, has_stats, palette)
        } else {
            let content =
                views_info_shared::subpage_content(state, app, peer_id, active_tab, palette);
            let scroll = scrollable(content)
                .id(iced::widget::Id::new(INFO_SUBPAGE_SCROLL_ID))
                .height(Fill)
                .width(Fill)
                .style(move |_, status| style::thin_scrollable(&palette, status))
                .on_scroll(|viewport| Message::InfoPanelScrolled {
                    offset_y: viewport.absolute_offset().y,
                    viewport_height: viewport.bounds().height,
                    content_height: viewport.content_bounds().height,
                });
            column![
                views_info_shared::subpage_tab_bar(active_tab, is_group, has_stats, palette),
                style::divider_h(palette),
                scroll,
            ]
            .width(Fill)
            .height(Fill)
            .into()
        }
    } else {
        container(
            text(app.label(MessageKey::MainInfoEmpty))
                .size(13)
                .color(secondary),
        )
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .padding(16.0)
        .into()
    };

    let width = match app.main.layout.info_panel {
        InfoPanelPlacement::NarrowPane => Fill,
        InfoPanelPlacement::Side | InfoPanelPlacement::Overlay => {
            Length::Fixed(style::INFO_PANEL_WIDTH)
        }
    };

    container(column![header, body].width(Fill).height(Fill))
        .width(width)
        .height(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn resolve_active_tab(state: &Desktop, app: &App) -> InfoTab {
    let peer = app
        .main
        .chat_pane
        .peer_id
        .and_then(|id| app.main.chat_list.peer(id));
    let is_group = peer.is_some_and(|p| {
        matches!(
            p.kind,
            PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
        )
    });
    let has_stats =
        peer.is_some_and(|p| matches!(p.kind, PeerKind::Supergroup | PeerKind::Channel));
    match state.info_tab() {
        InfoTab::Members if !is_group => InfoTab::Overview,
        InfoTab::Stats if !has_stats => InfoTab::Overview,
        other => other,
    }
}

fn overview_body<'a>(
    app: &'a App,
    peer_id: PeerId,
    peer: Option<&'a Peer>,
    is_group: bool,
    has_stats: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let admin = app
        .main
        .community
        .admin
        .as_ref()
        .filter(|info| info.peer_id == peer_id);

    let title = peer
        .map(|p| p.display_name.clone())
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| {
            if !app.main.header.title.is_empty() {
                app.main.header.title.clone()
            } else {
                format!("Chat {}", peer_id.0)
            }
        });
    let initials = avatar_initials(&title);
    let bg_hex = avatar_color(peer_id);
    let avatar_path = app
        .main
        .header
        .avatar_path
        .as_deref()
        .or_else(|| peer.and_then(|p| p.avatar_ref.as_deref()));
    let is_channel = peer.is_some_and(|p| p.kind == PeerKind::Channel);
    let status = peer_subtitle(app, peer, admin);

    let avatar = style::avatar_widget(avatar_path, initials, bg_hex, 86.0, 30);

    let profile_card = container(
        column![
            avatar,
            space().height(Length::Fixed(10.0)),
            text(style::truncate_width(&title, 268.0, 17.0))
                .size(17)
                .font(style::font_semibold())
                .color(primary),
            text(status).size(13).color(
                if app.main.header.online == Some(true) || app.main.header.typing {
                    accent
                } else {
                    secondary
                },
            ),
            space().height(Length::Fixed(12.0)),
            action_tiles_row(app, peer_id, peer, is_group, has_stats, palette),
        ]
        .spacing(2.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding {
        top: 4.0,
        right: 16.0,
        bottom: 16.0,
        left: 16.0,
    })
    .width(Fill);

    let mut sections = Column::new().width(Fill).push(profile_card);

    if let Some(meta) = metadata_section(app, peer, admin, palette) {
        sections = sections.push(style_ui::section_band(palette)).push(meta);
    }

    sections = sections
        .push(style_ui::section_band(palette))
        .push(shared_media_section(app, peer_id, palette));

    if is_group {
        sections = sections
            .push(style_ui::section_band(palette))
            .push(community_overview_section(
                peer, admin, is_channel, has_stats, palette,
            ));

        let joined = peer.is_none_or(|p| !p.is_unjoined_channel());
        if joined {
            let leave_label = if is_channel {
                "Leave channel"
            } else {
                "Leave group"
            };
            sections = sections.push(style_ui::section_band(palette)).push(
                container(
                    button(
                        row![
                            icon(
                                Icon::Logout,
                                18.0,
                                style::color(palette.colors.status_error)
                            ),
                            text(leave_label)
                                .size(14)
                                .color(style::color(palette.colors.status_error)),
                        ]
                        .spacing(16.0)
                        .align_y(Alignment::Center)
                        .width(Fill),
                    )
                    .on_press(Message::AdminLeave)
                    .padding(Padding::from([11.0, 20.0]))
                    .width(Fill)
                    .style(move |_, status| style_ui::info_danger_row(&palette, status)),
                )
                .padding(Padding::from([4.0, 0.0]))
                .width(Fill),
            );
        }
    }

    scrollable(sections)
        .height(Fill)
        .width(Fill)
        .style(move |_, status| style::thin_scrollable(&palette, status))
        .into()
}

pub(super) fn peer_subtitle(
    app: &App,
    peer: Option<&Peer>,
    admin: Option<&ChatFullInfo>,
) -> String {
    match app.main.header.status() {
        ChatStatus::Typing => app.label(MessageKey::MainTyping),
        ChatStatus::Online => app.label(MessageKey::MainOnline),
        ChatStatus::Offline => "last seen recently".to_string(),
        ChatStatus::Unknown => {
            let is_channel = peer.is_some_and(|p| p.kind == PeerKind::Channel);
            if let Some(count) = admin.and_then(|info| info.member_count) {
                return style_ui::format_peer_count(count, is_channel);
            }
            match peer.map(|p| p.kind) {
                Some(PeerKind::Channel) => "Channel".to_string(),
                Some(PeerKind::Group | PeerKind::Supergroup) => "Group".to_string(),
                _ => "last seen recently".to_string(),
            }
        }
    }
}

fn action_tiles_row<'a>(
    app: &'a App,
    peer_id: PeerId,
    peer: Option<&'a Peer>,
    is_group: bool,
    has_stats: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let unjoined = peer.is_some_and(Peer::is_unjoined_channel);
    let mut row_tiles = Row::new().spacing(8.0).width(Fill);

    if let Some(peer) = peer.filter(|_| unjoined) {
        let membership = peer.membership();
        let loading = app
            .main
            .community
            .join_loading
            .is_some_and(|(id, _)| id == peer_id);
        row_tiles = row_tiles.push(action_tile(
            Icon::UserPlus,
            if loading { "Joining…" } else { "Join" },
            (!loading).then_some(Message::JoinChannel(peer_id, false)),
            false,
            palette,
        ));
        if peer.kind == PeerKind::Channel && !membership.in_news {
            row_tiles = row_tiles.push(action_tile(
                Icon::Bell,
                "News",
                (!loading).then_some(Message::JoinChannel(peer_id, true)),
                false,
                palette,
            ));
        }
        row_tiles = row_tiles.push(action_tile(
            Icon::Search,
            "Search",
            Some(Message::ToggleChatSearch),
            false,
            palette,
        ));
        return row_tiles.into();
    }

    row_tiles = row_tiles.push(action_tile(
        Icon::Search,
        "Search",
        Some(Message::ToggleChatSearch),
        false,
        palette,
    ));

    if is_group {
        row_tiles = row_tiles.push(action_tile(
            Icon::Settings,
            "Manage",
            Some(Message::SelectInfoTab(InfoTab::Members)),
            false,
            palette,
        ));
        if has_stats {
            row_tiles = row_tiles.push(action_tile(
                Icon::Chart,
                "Stats",
                Some(Message::SelectInfoTab(InfoTab::Stats)),
                false,
                palette,
            ));
        } else {
            row_tiles = row_tiles.push(action_tile(
                Icon::Logout,
                "Leave",
                Some(Message::AdminLeave),
                true,
                palette,
            ));
        }
    } else {
        row_tiles = row_tiles.push(action_tile(
            Icon::Photo,
            "Media",
            Some(Message::SelectInfoTab(InfoTab::Media)),
            false,
            palette,
        ));
        row_tiles = row_tiles.push(action_tile(
            Icon::Clock,
            "Scheduled",
            Some(Message::ToggleScheduledPanel),
            false,
            palette,
        ));
    }

    row_tiles.into()
}

fn action_tile<'a>(
    glyph: Icon,
    label: &'a str,
    on_press: Option<Message>,
    danger: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let tint = if danger {
        style::color(palette.colors.status_error)
    } else {
        style::color(palette.colors.text_primary)
    };
    let label_color = if danger {
        style::color(palette.colors.status_error)
    } else {
        style::color(palette.colors.text_secondary)
    };
    button(
        column![
            icon(glyph, 19.0, tint),
            text(label)
                .size(11)
                .font(style::font_medium())
                .color(label_color),
        ]
        .spacing(5.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .on_press_maybe(on_press)
    .padding(Padding::from([10.0, 6.0]))
    .width(Length::FillPortion(1))
    .style(move |_, status| style_ui::info_action_tile(&palette, danger, status))
    .into()
}

fn metadata_section<'a>(
    app: &'a App,
    peer: Option<&'a Peer>,
    admin: Option<&'a ChatFullInfo>,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let mut details = Column::new()
        .spacing(12.0)
        .padding(Padding::from([12.0, 18.0]))
        .width(Fill);

    if let Some(username) = peer.and_then(|p| p.username.as_deref()) {
        let link = format!("t.me/{username}");
        let copy_url = format!("https://t.me/{username}");
        details = details.push(
            button(
                row![
                    column![
                        text(link).size(14).color(accent),
                        text("Link").size(12).color(secondary),
                    ]
                    .spacing(1.0)
                    .width(Fill),
                    icon(Icon::Copy, 16.0, accent),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::CopyText(copy_url))
            .padding(Padding::from([2.0, 0.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    if let Some(about) = admin
        .and_then(|info| info.about.as_deref())
        .map(str::trim)
        .filter(|text| !text.is_empty())
    {
        details = details.push(
            column![
                text(about).size(13).color(primary),
                text("Description").size(12).color(secondary),
            ]
            .spacing(2.0)
            .width(Fill),
        );
    }

    if let Some(phone) = peer.and_then(|p| p.phone.as_deref()) {
        details = details.push(
            column![
                text(phone).size(14).color(primary),
                text("Mobile").size(12).color(secondary),
            ]
            .spacing(1.0)
            .width(Fill),
        );
    }

    let notif_icon = if app.main.header.muted {
        Icon::Mute
    } else {
        Icon::Bell
    };
    let notif_status = if app.main.header.muted {
        "Muted"
    } else {
        "Notifications On"
    };
    details = details.push(
        row![
            icon(notif_icon, 18.0, secondary),
            column![
                text(notif_status).size(14).color(primary),
                text("Notifications").size(12).color(secondary),
            ]
            .spacing(1.0),
        ]
        .spacing(16.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );

    Some(details.into())
}

fn shared_media_section<'a>(
    app: &'a App,
    peer_id: PeerId,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let entries: Vec<(Icon, String, InfoTab)> =
        if let Some(counts) = app.main.shared_media.counts_for(peer_id) {
            let all = [
                (
                    counts.photos,
                    Icon::Photo,
                    count_label(counts.photos, "photo", "photos"),
                    InfoTab::Media,
                ),
                (
                    counts.videos,
                    Icon::Video,
                    count_label(counts.videos, "video", "videos"),
                    InfoTab::Videos,
                ),
                (
                    counts.files,
                    Icon::Document,
                    count_label(counts.files, "file", "files"),
                    InfoTab::Files,
                ),
                (
                    counts.links,
                    Icon::Link,
                    count_label(counts.links, "shared link", "shared links"),
                    InfoTab::Links,
                ),
            ];
            let has_nonzero = all.iter().any(|(count, _, _, _)| *count > 0);
            all.into_iter()
                .filter(|(count, _, _, _)| !has_nonzero || *count > 0)
                .map(|(_, glyph, label, tab)| (glyph, label, tab))
                .collect()
        } else {
            vec![
                (Icon::Photo, "Photos".to_string(), InfoTab::Media),
                (Icon::Video, "Videos".to_string(), InfoTab::Videos),
                (Icon::Document, "Files".to_string(), InfoTab::Files),
                (Icon::Link, "Shared links".to_string(), InfoTab::Links),
            ]
        };

    let mut rows = Column::new().spacing(0.0).width(Fill);
    for (glyph, label, tab) in entries {
        rows = rows.push(
            button(
                row![
                    icon(glyph, 19.0, secondary),
                    text(label).size(14).color(primary),
                    space().width(Fill),
                ]
                .spacing(16.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::SelectInfoTab(tab))
            .padding(Padding::from([10.0, 20.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    container(rows)
        .padding(Padding::from([4.0, 0.0]))
        .width(Fill)
        .into()
}

fn community_overview_section<'a>(
    peer: Option<&'a Peer>,
    admin: Option<&'a ChatFullInfo>,
    is_channel: bool,
    has_stats: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut col = Column::new()
        .spacing(0.0)
        .padding(Padding::from([4.0, 0.0]))
        .width(Fill);

    if is_channel {
        let sub_label = admin
            .and_then(|info| info.member_count)
            .map(|count| style_ui::format_peer_count(count, true))
            .unwrap_or_else(|| "Subscribers".to_string());
        col = col.push(
            button(
                row![
                    icon(Icon::Users, 19.0, secondary),
                    text(sub_label).size(14).color(primary),
                    space().width(Fill),
                    icon(Icon::UserPlus, 18.0, secondary),
                ]
                .spacing(16.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::SelectInfoTab(InfoTab::Members))
            .padding(Padding::from([10.0, 20.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );

        let admin_count = admin
            .map(|info| {
                info.members
                    .iter()
                    .filter(|m| {
                        matches!(
                            m.role,
                            ChatMemberRole::Owner | ChatMemberRole::Administrator
                        )
                    })
                    .count() as u32
            })
            .unwrap_or(0);
        if admin_count > 0 {
            col = col.push(
                button(
                    row![
                        icon(Icon::Shield, 19.0, secondary),
                        text(count_label(admin_count, "administrator", "administrators"))
                            .size(14)
                            .color(primary),
                        space().width(Fill),
                    ]
                    .spacing(16.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
                )
                .on_press(Message::SelectInfoTab(InfoTab::Members))
                .padding(Padding::from([10.0, 20.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, false, status)),
            );
        }
    } else {
        let header_label = admin
            .and_then(|info| info.member_count)
            .map(|count| format!("{} MEMBERS", style_ui::format_comma_count(count)))
            .unwrap_or_else(|| "MEMBERS".to_string());
        col = col.push(
            button(
                row![
                    icon(Icon::Users, 18.0, secondary),
                    text(header_label)
                        .size(12)
                        .font(style::font_semibold())
                        .color(secondary),
                    space().width(Fill),
                    text("Manage").size(12).color(accent),
                ]
                .spacing(14.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::SelectInfoTab(InfoTab::Members))
            .padding(Padding::from([10.0, 20.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );

        if let Some(info) = admin {
            for member in info.members.iter().take(10) {
                col = col.push(inline_member_preview_row(member, palette));
            }
        }
    }

    if has_stats {
        col = col.push(
            button(
                row![
                    icon(Icon::Chart, 19.0, secondary),
                    text("Statistics").size(14).color(primary),
                    space().width(Fill),
                    icon(Icon::ChevronRight, 16.0, secondary),
                ]
                .spacing(16.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::SelectInfoTab(InfoTab::Stats))
            .padding(Padding::from([10.0, 20.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    let _ = peer;
    col.into()
}

fn inline_member_preview_row<'a>(
    member: &'a ChatMember,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let name = if !member.user.display_name.trim().is_empty() {
        member.user.display_name.clone()
    } else if let Some(u) = &member.user.username {
        format!("@{u}")
    } else {
        format!("User {}", member.user.id.0)
    };
    let initials = avatar_initials(&name);
    let avatar = style::avatar_widget(
        member.user.avatar_ref.as_deref(),
        initials,
        avatar_color(member.user.id),
        38.0,
        13,
    );
    let role_sub = match member.role {
        ChatMemberRole::Owner => "owner",
        ChatMemberRole::Administrator => "admin",
        ChatMemberRole::Banned => "banned",
        ChatMemberRole::Member => "last seen recently",
    };
    let is_elevated = matches!(
        member.role,
        ChatMemberRole::Owner | ChatMemberRole::Administrator
    );
    let subtitle = member
        .rank
        .as_deref()
        .filter(|r| !r.trim().is_empty())
        .unwrap_or(role_sub);

    button(
        row![
            avatar,
            column![
                text(style::truncate_width(&name, 204.0, 13.5))
                    .size(13)
                    .font(style::font_semibold())
                    .color(primary),
                text(subtitle)
                    .size(12)
                    .color(if is_elevated { accent } else { secondary }),
            ]
            .spacing(1.0)
            .width(Fill),
        ]
        .spacing(12.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::SelectInfoTab(InfoTab::Members))
    .padding(Padding::from([6.0, 18.0]))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

fn count_label(count: u32, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{} {plural}", style_ui::format_comma_count(count))
    }
}

#[cfg(test)]
mod tests {
    use super::count_label;

    #[test]
    fn shared_media_count_labels_pluralize() {
        assert_eq!(count_label(1, "photo", "photos"), "1 photo");
        assert_eq!(count_label(2, "photo", "photos"), "2 photos");
        assert_eq!(count_label(0, "video", "videos"), "0 videos");
        assert_eq!(count_label(5_650, "photo", "photos"), "5,650 photos");
        assert_eq!(
            count_label(1, "shared link", "shared links"),
            "1 shared link"
        );
        assert_eq!(
            count_label(5, "shared link", "shared links"),
            "5 shared links"
        );
    }
}
