//! Telegram Desktop 300px Right Info Panel: peer identity card, metadata rows,
//! notification state, and Shared Media / Files / Links tabs.

use iced::widget::{button, column, container, row, scrollable, space, text, Column};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::model::{MediaKind, PeerKind};
use tgx_desktop::chat_list::{avatar_color, avatar_initials};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::layout::InfoPanelPlacement;
use tgx_desktop::media::format_size;
use tgx_desktop::message_list::{ChatStatus, LinkTarget, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::views_community;
use super::{Desktop, InfoTab, Message};

pub fn info_panel<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let header = container(
        row![
            text("Chat Info")
                .size(16)
                .font(style::font_semibold())
                .color(primary),
            space().width(Fill),
            button(icon(Icon::Close, 18.0, secondary))
                .on_press(Message::CloseInfoPanel)
                .padding(6.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([0.0, 14.0]))
    .center_y(Length::Fixed(style::HEADER_HEIGHT))
    .width(Fill);

    let body: Element<'_, Message> = if let Some(peer_id) = app.main.chat_pane.peer_id {
        let peer = app.main.chat_list.peer(peer_id);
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
        let status = match app.main.header.status() {
            ChatStatus::Typing => app.label(MessageKey::MainTyping),
            ChatStatus::Online => app.label(MessageKey::MainOnline),
            ChatStatus::Offline => "last seen recently".to_string(),
            ChatStatus::Unknown => match peer.map(|p| p.kind) {
                Some(PeerKind::Channel) => "Channel".to_string(),
                Some(PeerKind::Group | PeerKind::Supergroup) => "Group".to_string(),
                _ => "last seen recently".to_string(),
            },
        };

        let avatar = style::avatar_widget(avatar_path, initials, bg_hex, 76.0, 26);

        let profile_card = container(
            column![
                avatar,
                space().height(Length::Fixed(10.0)),
                text(style::truncate_line(&title, 26))
                    .size(17)
                    .font(style::font_semibold())
                    .color(primary),
                text(status).size(12).color(
                    if app.main.header.online == Some(true) || app.main.header.typing {
                        accent
                    } else {
                        secondary
                    },
                ),
            ]
            .spacing(2.0)
            .align_x(Alignment::Center)
            .width(Fill),
        )
        .padding(Padding::from([18.0, 16.0]))
        .width(Fill);

        let mut details = Column::new()
            .spacing(12.0)
            .padding(Padding::from([14.0, 16.0]))
            .width(Fill);

        if let Some(username) = peer.and_then(|p| p.username.as_deref()) {
            details = details.push(username_row(username, palette));
        }
        if let Some(phone) = peer.and_then(|p| p.phone.as_deref()) {
            details = details.push(meta_row(Icon::User, phone.to_string(), "Phone", palette));
        }
        details = details.push(meta_row(
            Icon::Bell,
            if app.main.header.muted {
                "Muted".to_string()
            } else {
                "Notifications On".to_string()
            },
            "Notifications",
            palette,
        ));
        if let Some(peer) = peer.filter(|peer| peer.is_unjoined_channel()) {
            details = details.push(super::views_chat::join_channel_actions(app, peer, palette));
        }

        let is_group = peer.is_some_and(|p| {
            matches!(
                p.kind,
                PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
            )
        });
        let has_stats =
            peer.is_some_and(|p| matches!(p.kind, PeerKind::Supergroup | PeerKind::Channel));
        let requested_tab = state.info_tab();
        let active_tab = match requested_tab {
            InfoTab::Members if !is_group => InfoTab::Media,
            InfoTab::Stats if !has_stats => InfoTab::Media,
            other => other,
        };
        let mut tab_bar = row![
            tab_button("Media", InfoTab::Media, active_tab, palette),
            tab_button("Files", InfoTab::Files, active_tab, palette),
            tab_button("Links", InfoTab::Links, active_tab, palette),
        ];
        if is_group {
            tab_bar = tab_bar.push(tab_button("Members", InfoTab::Members, active_tab, palette));
        }
        if has_stats {
            tab_bar = tab_bar.push(tab_button("Stats", InfoTab::Stats, active_tab, palette));
        }
        let tab_bar = tab_bar.width(Fill);

        let tab_content = shared_tab_content(state, app, peer_id, active_tab, palette);

        let mut sections = Column::new().width(Fill);
        sections = sections
            .push(profile_card)
            .push(style::divider_h(palette))
            .push(details);
        if let Some(summary) = shared_media_summary(app, peer_id, palette) {
            sections = sections.push(style::divider_h(palette)).push(summary);
        }
        sections = sections
            .push(style::divider_h(palette))
            .push(tab_bar)
            .push(style::divider_h(palette))
            .push(tab_content);

        scrollable(sections)
            .height(Fill)
            .width(Fill)
            .style(move |_, status| style::thin_scrollable(&palette, status))
            .into()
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

    container(
        column![header, style::divider_h(palette), body]
            .width(Fill)
            .height(Fill),
    )
    .width(width)
    .height(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}

fn username_row<'a>(username: &'a str, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    button(
        row![
            icon(Icon::Info, 18.0, secondary),
            column![
                text(format!("@{username}")).size(14).color(accent),
                text("Username").size(11).color(secondary),
            ]
            .spacing(1.0),
        ]
        .spacing(14.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::CopyText(format!("@{username}")))
    .padding(0)
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

fn shared_media_summary<'a>(
    app: &'a App,
    peer_id: tgx_core::model::PeerId,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let counts = app.main.shared_media.counts_for(peer_id)?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let entries = [
        (
            Icon::Photo,
            count_label(counts.photos, "photo", "photos"),
            InfoTab::Media,
        ),
        (
            Icon::Video,
            count_label(counts.videos, "video", "videos"),
            InfoTab::Media,
        ),
        (
            Icon::Document,
            count_label(counts.files, "file", "files"),
            InfoTab::Files,
        ),
        (
            Icon::Globe,
            count_label(counts.links, "shared link", "shared links"),
            InfoTab::Links,
        ),
    ];
    let mut rows = Column::new().spacing(2.0).width(Fill);
    for (glyph, label, tab) in entries {
        rows = rows.push(
            button(
                row![
                    icon(glyph, 18.0, secondary),
                    text(label).size(14).color(primary)
                ]
                .spacing(14.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::SelectInfoTab(tab))
            .padding(Padding::from([7.0, 14.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }
    Some(
        container(
            column![
                text("Shared media")
                    .size(11)
                    .font(style::font_semibold())
                    .color(secondary),
                rows,
            ]
            .spacing(4.0)
            .width(Fill),
        )
        .padding(Padding::from([8.0, 8.0]))
        .width(Fill)
        .into(),
    )
}

fn count_label(count: u32, singular: &str, plural: &str) -> String {
    if count == 1 {
        format!("1 {singular}")
    } else {
        format!("{count} {plural}")
    }
}

fn meta_row<'a>(
    glyph: Icon,
    value: String,
    caption: &'a str,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    row![
        icon(glyph, 18.0, secondary),
        column![
            text(value).size(14).color(primary),
            text(caption).size(11).color(secondary),
        ]
        .spacing(1.0),
    ]
    .spacing(14.0)
    .align_y(Alignment::Center)
    .width(Fill)
    .into()
}

fn tab_button<'a>(
    label: &'a str,
    tab: InfoTab,
    active_tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let active = tab == active_tab;
    let label_color = if active {
        style::color(palette.colors.accent)
    } else {
        style::color(palette.colors.text_secondary)
    };
    let bar = container(space())
        .width(Fill)
        .height(Length::Fixed(2.5))
        .style(move |_| {
            container::Style::default().background(if active {
                style::color(palette.colors.accent)
            } else {
                Color::TRANSPARENT
            })
        });

    button(
        column![
            container(
                text(label)
                    .size(13)
                    .font(if active {
                        style::font_semibold()
                    } else {
                        style::font_regular()
                    })
                    .color(label_color),
            )
            .padding(Padding::from([10.0, 0.0]))
            .center_x(Fill)
            .width(Fill),
            bar,
        ]
        .width(Fill),
    )
    .on_press(Message::SelectInfoTab(tab))
    .padding(0)
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

fn shared_tab_content<'a>(
    state: &'a Desktop,
    app: &'a App,
    peer_id: tgx_core::model::PeerId,
    tab: InfoTab,
    palette: ThemePalette,
) -> Element<'a, Message> {
    match tab {
        InfoTab::Members => {
            return views_community::admin_members_tab(app, peer_id, palette);
        }
        InfoTab::Stats => {
            return views_community::admin_stats_tab(app, peer_id, palette);
        }
        _ => {}
    }
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut rows = Column::new()
        .spacing(6.0)
        .padding(Padding::from([12.0, 14.0]))
        .width(Fill);

    let mut count = 0usize;
    for item in state.message_items() {
        let bubbles: Vec<&_> = match item {
            MessageListItem::Message(bubble) => vec![bubble.as_ref()],
            MessageListItem::Album { bubbles, .. } => bubbles.iter().collect(),
            _ => Vec::new(),
        };
        for bubble in bubbles {
            match tab {
                InfoTab::Media => {
                    if let Some(media) = &bubble.media {
                        if matches!(media.kind, MediaKind::Photo | MediaKind::Video) {
                            count += 1;
                            let name = media
                                .file_name
                                .clone()
                                .unwrap_or_else(|| format!("Photo #{}", bubble.message_id.0));
                            rows = rows.push(
                                button(
                                    row![
                                        icon(Icon::Photo, 18.0, accent),
                                        column![
                                            text(style::truncate_line(&name, 26)).size(13),
                                            text(format_size(media.size)).size(11).color(secondary),
                                        ]
                                        .spacing(1.0),
                                    ]
                                    .spacing(10.0)
                                    .align_y(Alignment::Center)
                                    .width(Fill),
                                )
                                .on_press(Message::OpenPhotoViewer(bubble.message_id))
                                .padding(Padding::from([6.0, 8.0]))
                                .width(Fill)
                                .style(move |_, status| {
                                    style::list_item_button(&palette, false, status)
                                }),
                            );
                        }
                    }
                }
                InfoTab::Files => {
                    if let Some(media) = &bubble.media {
                        if !matches!(media.kind, MediaKind::Photo | MediaKind::Video) {
                            count += 1;
                            let name = media
                                .file_name
                                .clone()
                                .unwrap_or_else(|| format!("File #{}", bubble.message_id.0));
                            rows = rows.push(
                                button(
                                    row![
                                        icon(Icon::Document, 18.0, accent),
                                        column![
                                            text(style::truncate_line(&name, 26)).size(13),
                                            text(format_size(media.size)).size(11).color(secondary),
                                        ]
                                        .spacing(1.0),
                                    ]
                                    .spacing(10.0)
                                    .align_y(Alignment::Center)
                                    .width(Fill),
                                )
                                .on_press(Message::DownloadMedia(bubble.message_id))
                                .padding(Padding::from([6.0, 8.0]))
                                .width(Fill)
                                .style(move |_, status| {
                                    style::list_item_button(&palette, false, status)
                                }),
                            );
                        }
                    }
                }
                InfoTab::Links => {
                    for (label, url) in bubble.rich_text.url_links() {
                        count += 1;
                        let mut info = column![text(style::truncate_line(&label, 34))
                            .size(13)
                            .color(accent)];
                        if label != url {
                            info = info.push(
                                text(style::truncate_line(&url, 40))
                                    .size(10)
                                    .color(secondary),
                            );
                        }
                        info =
                            info.push(text(bubble.header.time.clone()).size(11).color(secondary));
                        rows = rows.push(
                            button(info.spacing(2.0))
                                .on_press(Message::OpenLinkTarget(LinkTarget::Url(url)))
                                .padding(Padding::from([6.0, 8.0]))
                                .width(Fill)
                                .style(move |_, status| {
                                    style::list_item_button(&palette, false, status)
                                }),
                        );
                        if count >= 24 {
                            break;
                        }
                    }
                }
                InfoTab::Members | InfoTab::Stats => {}
            }
            if count >= 24 {
                break;
            }
        }
        if count >= 24 {
            break;
        }
    }

    if count == 0 {
        return container(
            text(match tab {
                InfoTab::Media => "No shared media loaded",
                InfoTab::Files => "No shared files loaded",
                InfoTab::Links => "No shared links loaded",
                InfoTab::Members => "No members loaded",
                InfoTab::Stats => "No statistics loaded",
            })
            .size(13)
            .color(secondary),
        )
        .padding(24.0)
        .width(Fill)
        .center_x(Fill)
        .into();
    }

    rows.into()
}

#[cfg(test)]
mod tests {
    use super::count_label;

    #[test]
    fn shared_media_count_labels_pluralize() {
        assert_eq!(count_label(1, "photo", "photos"), "1 photo");
        assert_eq!(count_label(2, "photo", "photos"), "2 photos");
        assert_eq!(count_label(0, "video", "videos"), "0 videos");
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
