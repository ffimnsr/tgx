//! Telegram Desktop active chat pane: docked 56px header, optional in-chat
//! search bar, chat canvas with left/right aligned asymmetric bubbles, floating
//! jump-to-bottom button, and docked borderless composer.

use iced::widget::{button, column, container, row, space, stack, text, text_input, Column, Row};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::api::ConnectionState;
use tgx_core::model::{MediaKind, PeerKind, SendState};
use tgx_desktop::composer::SendButtonState;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::layout::LayoutMode;
use tgx_desktop::media::format_size;
use tgx_desktop::message_list::{ChatStatus, MediaPhase, MessageBubble, MessageListItem};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::widgets::virtual_list;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::view::error_text;
use super::{Desktop, Message};

pub fn chat_pane<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let wallpaper = app.theme.wallpaper().map(str::to_string);
    let Some(peer_id) = app.main.chat_pane.peer_id else {
        let pill = container(
            text(app.label(MessageKey::MainChatEmpty))
                .size(13)
                .font(style::font_medium())
                .color(Color::WHITE),
        )
        .padding(Padding::from([6.0, 16.0]))
        .style(move |_| style::date_pill(&palette));

        return container(pill)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .style(move |_| style::chat_canvas(&palette, wallpaper.as_deref()))
            .into();
    };

    let mut pane = Column::new().height(Fill).width(Fill);
    pane = pane.push(chat_header(app, peer_id, palette));
    pane = pane.push(style::divider_h(palette));

    if app.main.header.search_open {
        pane = pane.push(in_chat_search_bar(app, palette));
        pane = pane.push(style::divider_h(palette));
    }

    let items = state.message_items();
    let history_area: Element<'_, Message> = if items.is_empty() {
        let empty_pill = container(
            text(app.label(MessageKey::MainChatEmpty))
                .size(13)
                .font(style::font_medium())
                .color(Color::WHITE),
        )
        .padding(Padding::from([6.0, 16.0]))
        .style(move |_| style::date_pill(&palette));

        container(empty_pill)
            .height(Fill)
            .width(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .into()
    } else {
        let mut message_stack_items: Vec<Element<'_, Message>> = Vec::new();
        let list = virtual_list::view(
            state.message_scroll(),
            |index| message_item(items, index, app, palette),
            Message::ScrollMessages,
        );
        message_stack_items.push(container(list).height(Fill).width(Fill).into());

        if app.main.chat_pane.has_more_older {
            let load_pill = button(
                container(
                    text("Load earlier messages")
                        .size(12)
                        .font(style::font_medium())
                        .color(Color::WHITE),
                )
                .padding(Padding::from([5.0, 12.0]))
                .style(move |_| style::date_pill(&palette)),
            )
            .on_press(Message::LoadOlder)
            .padding(0)
            .style(|_, _| button::Style::default());

            if state.message_scroll().scroll_offset() <= 24.0 {
                message_stack_items.push(
                    container(load_pill)
                        .width(Fill)
                        .height(Fill)
                        .align_top(Fill)
                        .center_x(Fill)
                        .padding(Padding::from([10.0, 0.0]))
                        .into(),
                );
            }
        }

        if !app.main.chat_pane.at_bottom {
            let secondary = style::color(palette.colors.text_secondary);
            let fab = button(
                container(icon(Icon::ArrowDown, 20.0, secondary))
                    .center_x(Length::Fixed(44.0))
                    .center_y(Length::Fixed(44.0)),
            )
            .on_press(Message::JumpToBottom)
            .padding(0)
            .style(move |_, status| style::fab_button(&palette, status));

            message_stack_items.push(
                container(fab)
                    .width(Fill)
                    .height(Fill)
                    .align_right(Fill)
                    .align_bottom(Fill)
                    .padding(16.0)
                    .into(),
            );
        }

        stack(message_stack_items).width(Fill).height(Fill).into()
    };

    let canvas = container(history_area)
        .width(Fill)
        .height(Fill)
        .style(move |_| style::chat_canvas(&palette, wallpaper.as_deref()));

    pane = pane.push(canvas);
    pane = pane.push(style::divider_h(palette));
    pane = pane.push(composer_area(app, palette));

    pane.into()
}

fn chat_header<'a>(
    app: &'a App,
    peer_id: tgx_core::model::PeerId,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let mut header = Row::new()
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill);

    if app.main.layout.mode == LayoutMode::Narrow {
        header = header.push(
            button(icon(Icon::Back, 20.0, secondary))
                .on_press(Message::MainBack)
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
    }

    let title = if app.main.header.title.is_empty() {
        app.main
            .chat_list
            .peer(peer_id)
            .map(|peer| peer.display_name.clone())
            .unwrap_or_else(|| format!("Chat {}", peer_id.0))
    } else {
        app.main.header.title.clone()
    };

    let avatar_initials = if app.main.header.avatar_initials.is_empty() {
        tgx_desktop::chat_list::avatar_initials(&title)
    } else {
        app.main.header.avatar_initials.clone()
    };
    let avatar_color = if app.main.header.avatar_color == 0 {
        tgx_desktop::chat_list::avatar_color(peer_id)
    } else {
        app.main.header.avatar_color
    };

    let peer = app.main.chat_list.peer(peer_id);
    let avatar_path = app
        .main
        .header
        .avatar_path
        .as_deref()
        .or_else(|| peer.and_then(|p| p.avatar_ref.as_deref()));

    let avatar = style::avatar_widget(avatar_path, avatar_initials, avatar_color, 38.0, 14);

    let status_text = match app.main.header.status() {
        ChatStatus::Typing => app.label(MessageKey::MainTyping),
        ChatStatus::Online => app.label(MessageKey::MainOnline),
        ChatStatus::Offline => "last seen recently".to_string(),
        ChatStatus::Unknown => peer
            .and_then(|p| p.username.as_deref().map(|u| format!("@{u}")))
            .unwrap_or_else(|| match peer.map(|p| p.kind) {
                Some(PeerKind::Channel) => "Channel".to_string(),
                Some(PeerKind::Group) => "Group".to_string(),
                _ => "last seen recently".to_string(),
            }),
    };
    let status_color = if app.main.header.typing || app.main.header.online == Some(true) {
        accent
    } else {
        secondary
    };

    let title_block = button(
        row![
            avatar,
            column![
                text(style::truncate_line(&title, 36))
                    .size(15)
                    .font(style::font_semibold())
                    .color(primary),
                text(status_text).size(12).color(status_color),
            ]
            .spacing(1.0),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::ToggleInfoPanel)
    .padding(Padding::from([4.0, 6.0]))
    .style(move |_, status| style::list_item_button(&palette, false, status));

    header = header.push(title_block);
    header = header.push(space().width(Fill));

    let search_tint = if app.main.header.search_open {
        accent
    } else {
        secondary
    };
    header = header.push(
        button(icon(Icon::Search, 20.0, search_tint))
            .on_press(Message::ToggleChatSearch)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );

    let info_tint = if app.main.info_panel.is_some() {
        accent
    } else {
        secondary
    };
    header = header.push(
        button(icon(Icon::InfoSidebar, 20.0, info_tint))
            .on_press(Message::ToggleInfoPanel)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );

    if app.main.chat_pane.has_more_older {
        header = header.push(
            button(icon(Icon::Refresh, 18.0, secondary))
                .on_press(Message::LoadOlder)
                .padding(8.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
    }

    container(header)
        .padding(Padding::from([0.0, 12.0]))
        .center_y(Length::Fixed(style::HEADER_HEIGHT))
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn in_chat_search_bar<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let search = app.message_search();
    let count_label = if search.results.is_empty() {
        if search.query.is_empty() {
            String::new()
        } else {
            "0".to_string()
        }
    } else {
        format!("{} / {}", search.selected + 1, search.results.len())
    };

    let bar = row![
        icon(Icon::Search, 16.0, secondary),
        text_input("Search in chat...", &search.query)
            .on_input(Message::ChatSearchQuery)
            .padding(Padding::from([6.0, 10.0]))
            .size(13)
            .style(move |_, status| style::composer_input(&palette, status))
            .width(Fill),
        text(count_label).size(12).color(secondary),
        button(icon(Icon::ChevronUp, 16.0, secondary))
            .on_press(Message::ChatSearchPrev)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        button(icon(Icon::ChevronDown, 16.0, secondary))
            .on_press(Message::ChatSearchNext)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        button(icon(Icon::Close, 16.0, secondary))
            .on_press(Message::CloseChatSearch)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(6.0)
    .align_y(Alignment::Center)
    .width(Fill);

    container(bar)
        .padding(Padding::from([4.0, 12.0]))
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn message_item<'a>(
    items: &'a [MessageListItem],
    index: usize,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    match items.get(index) {
        Some(MessageListItem::DateSeparator { label, .. }) => {
            let pill = container(
                text(label.clone())
                    .size(12)
                    .font(style::font_semibold())
                    .color(Color::WHITE),
            )
            .padding(Padding::from([3.0, 12.0]))
            .style(move |_| style::date_pill(&palette));

            container(pill)
                .width(Fill)
                .center_x(Fill)
                .padding(Padding::from([8.0, 16.0]))
                .into()
        }
        Some(MessageListItem::Service { text: value, .. }) => {
            let pill = container(
                text(value.clone())
                    .size(12)
                    .font(style::font_medium())
                    .color(Color::WHITE),
            )
            .padding(Padding::from([3.0, 12.0]))
            .style(move |_| style::date_pill(&palette));

            container(pill)
                .width(Fill)
                .center_x(Fill)
                .padding(Padding::from([6.0, 16.0]))
                .into()
        }
        Some(MessageListItem::Message(bubble)) => {
            let show_sender = app
                .main
                .chat_pane
                .peer_id
                .and_then(|id| app.main.chat_list.peer(id))
                .is_some_and(|peer| peer.kind == PeerKind::Group);
            bubble_row(bubble, app, palette, show_sender)
        }
        Some(MessageListItem::Album { bubbles, .. }) => {
            let show_sender = app
                .main
                .chat_pane
                .peer_id
                .and_then(|id| app.main.chat_list.peer(id))
                .is_some_and(|peer| peer.kind == PeerKind::Group);
            album_row(bubbles, app, palette, show_sender)
        }
        None => space().into(),
    }
}

fn album_row<'a>(
    bubbles: &'a [MessageBubble],
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
) -> Element<'a, Message> {
    let Some(first) = bubbles.first() else {
        return space().into();
    };
    let outbound = first.header.outbound;
    let secondary = style::color(palette.colors.text_secondary);

    let mut grid = Column::new().spacing(4.0);
    for chunk in bubbles.chunks(2) {
        let mut r = Row::new().spacing(4.0);
        for item in chunk {
            let label = item
                .media
                .as_ref()
                .and_then(|m| m.file_name.clone())
                .unwrap_or_else(|| "Media".to_string());
            let tile = button(
                container(
                    column![
                        icon(Icon::Photo, 22.0, secondary),
                        text(style::truncate_line(&label, 14))
                            .size(11)
                            .color(secondary),
                    ]
                    .spacing(4.0)
                    .align_x(Alignment::Center),
                )
                .center_x(Length::Fixed(140.0))
                .center_y(Length::Fixed(88.0))
                .style(move |_| {
                    container::Style::default()
                        .background(style::color(palette.colors.surface_alt))
                        .border(iced::Border::default().rounded(8.0))
                }),
            )
            .on_press(Message::OpenPhotoViewer(item.message_id))
            .padding(0)
            .style(|_, _| button::Style::default());
            r = r.push(tile);
        }
        grid = grid.push(r);
    }

    let caption = bubbles
        .iter()
        .find_map(|b| {
            let text = b.rich_text.plain_text();
            (!text.is_empty()).then_some(text)
        })
        .unwrap_or_default();

    let mut inner = Column::new().spacing(6.0);
    if !outbound && show_sender {
        inner = inner.push(
            text(first.header.sender_name.clone())
                .size(13)
                .font(style::font_semibold())
                .color(style::color(first.header.avatar_color)),
        );
    }
    inner = inner.push(grid);
    if !caption.is_empty() {
        inner = inner.push(text(caption).size(14));
    }
    inner = inner.push(
        container(bubble_footer(first, app, palette))
            .width(Length::Shrink)
            .align_right(Length::Shrink),
    );

    align_bubble(
        container(inner)
            .padding(Padding::from([8.0, 10.0]))
            .max_width(style::MAX_BUBBLE_WIDTH)
            .style(move |_| style::bubble(&palette, outbound))
            .into(),
        first,
        outbound,
        show_sender,
    )
}

fn bubble_row<'a>(
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
    show_sender: bool,
) -> Element<'a, Message> {
    let outbound = bubble.header.outbound;
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let mut col = Column::new().spacing(4.0);

    if !outbound && show_sender {
        col = col.push(
            text(bubble.header.sender_name.clone())
                .size(13)
                .font(style::font_semibold())
                .color(style::color(bubble.header.avatar_color)),
        );
    }

    if let Some(forward) = &bubble.forward {
        col = col.push(
            text(format!("Forwarded from {}", forward.from))
                .size(12)
                .font(style::font_medium())
                .color(accent),
        );
    }

    if let Some(reply) = &bubble.reply {
        let reply_author = reply
            .sender_name
            .clone()
            .unwrap_or_else(|| "Reply".to_string());
        let bar = container(space())
            .width(Length::Fixed(3.0))
            .height(Length::Fixed(30.0))
            .style(move |_| {
                container::Style::default()
                    .background(accent)
                    .border(iced::Border::default().rounded(2.0))
            });
        let quote = container(
            row![
                bar,
                column![
                    text(style::truncate_line(&reply_author, 28))
                        .size(12)
                        .font(style::font_semibold())
                        .color(accent),
                    text(style::truncate_line(&reply.preview, 42))
                        .size(12)
                        .color(secondary),
                ]
                .spacing(1.0),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([4.0, 8.0]))
        .style(move |_| style::reply_quote(&palette, outbound));
        col = col.push(quote);
    }

    if let Some(media) = &bubble.media {
        col = col.push(media_card(bubble.message_id, media, app, palette));
    }

    let body = bubble.rich_text.plain_text();
    let inline_compact = !body.is_empty()
        && body.chars().count() <= 40
        && !body.contains('\n')
        && bubble.media.is_none()
        && bubble.send_error.is_none();

    if inline_compact {
        col = col.push(
            row![
                text(body).size(palette.font_body as f32),
                bubble_footer(bubble, app, palette),
            ]
            .spacing(10.0)
            .align_y(Alignment::End),
        );
    } else {
        if !body.is_empty() {
            col = col.push(text(body).size(palette.font_body as f32));
        }
        if let Some(error) = &bubble.send_error {
            col = col.push(
                text(error.clone())
                    .size(11)
                    .color(style::color(palette.colors.status_error)),
            );
        }
        col = col.push(bubble_footer(bubble, app, palette));
    }

    let bubble_card = container(col)
        .padding(Padding::from([7.0, 11.0]))
        .max_width(style::MAX_BUBBLE_WIDTH)
        .style(move |_| style::bubble(&palette, outbound));

    align_bubble(bubble_card.into(), bubble, outbound, show_sender)
}

fn align_bubble<'a>(
    card: Element<'a, Message>,
    bubble: &'a MessageBubble,
    outbound: bool,
    show_sender: bool,
) -> Element<'a, Message> {
    let row_content = if outbound {
        row![space().width(Fill), card].align_y(Alignment::End)
    } else if show_sender {
        let avatar = style::avatar_widget(
            bubble.header.avatar_path.as_deref(),
            bubble.header.avatar_initials.clone(),
            bubble.header.avatar_color,
            32.0,
            12,
        );
        row![avatar, card, space().width(Fill)]
            .spacing(8.0)
            .align_y(Alignment::End)
    } else {
        row![card, space().width(Fill)].align_y(Alignment::End)
    };

    container(row_content)
        .width(Fill)
        .padding(Padding::from([3.0, 16.0]))
        .into()
}

fn bubble_footer<'a>(
    bubble: &'a MessageBubble,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let outbound = bubble.header.outbound;
    let meta_color = if outbound && style::is_dark(&palette) {
        Color::from_rgba(1.0, 1.0, 1.0, 0.68)
    } else if outbound {
        style::color(0x5B8C5A)
    } else {
        style::color(palette.colors.text_secondary)
    };
    let reply_tint = Color {
        a: 0.42,
        ..meta_color
    };

    let mut meta = Row::new().spacing(4.0).align_y(Alignment::Center);

    if bubble.header.edited {
        meta = meta.push(text("edited").size(10).color(meta_color));
    }
    meta = meta.push(text(bubble.header.time.clone()).size(11).color(meta_color));

    if outbound {
        match bubble.send_state {
            SendState::Pending => {
                meta = meta.push(icon(Icon::Clock, 12.0, meta_color));
            }
            SendState::Sent => {
                meta = meta.push(icon(Icon::DoubleCheck, 14.0, meta_color));
            }
            SendState::Failed => {
                meta = meta.push(
                    text(app.label(MessageKey::ComposerSendFailed))
                        .size(10)
                        .color(style::color(palette.colors.status_error)),
                );
            }
        }
    }

    meta.push(
        button(icon(Icon::Reply, 11.0, reply_tint))
            .on_press(Message::ReplyTo(bubble.message_id))
            .padding(2.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    )
    .into()
}

fn media_card<'a>(
    message_id: tgx_core::model::MessageId,
    media: &'a tgx_desktop::message_list::MediaViewState,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let is_photo = media.kind == MediaKind::Photo;

    let badge_icon = match (&media.phase, is_photo) {
        (MediaPhase::Downloaded { .. }, true) => Icon::Photo,
        (MediaPhase::Downloaded { .. }, false) => Icon::Document,
        (MediaPhase::Downloading { .. }, _) => Icon::Clock,
        _ => Icon::Download,
    };

    let on_click = if is_photo {
        Message::OpenPhotoViewer(message_id)
    } else {
        Message::DownloadMedia(message_id)
    };

    let circle_btn = button(
        container(icon(badge_icon, 18.0, Color::WHITE))
            .center_x(Length::Fixed(38.0))
            .center_y(Length::Fixed(38.0))
            .style(move |_| style::avatar_circle(palette.colors.accent, 38.0)),
    )
    .on_press(on_click)
    .padding(0)
    .style(|_, _| button::Style::default());

    let title = media
        .file_name
        .clone()
        .unwrap_or_else(|| app.label(media.status_key()));

    let mut sub = format_size(media.size);
    if let Some(progress) = media.progress() {
        sub.push_str(&format!(" · {:.0}%", progress * 100.0));
    } else {
        sub.push_str(&format!(" · {}", app.label(media.status_key())));
    }

    row![
        circle_btn,
        column![
            text(style::truncate_line(&title, 28))
                .size(13)
                .font(style::font_medium()),
            text(sub).size(11).color(secondary),
        ]
        .spacing(2.0),
    ]
    .spacing(10.0)
    .align_y(Alignment::Center)
    .padding(Padding::from([4.0, 0.0]))
    .into()
}

fn composer_area<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    let mut stack_col = Column::new().width(Fill);

    if let Some(reply_id) = app.main.composer.reply_to {
        let preview = app
            .main
            .chat_pane
            .message(reply_id)
            .map(|m| style::truncate_line(&m.text, 56))
            .unwrap_or_else(|| format!("Message #{}", reply_id.0));
        stack_col = stack_col
            .push(context_strip(Icon::Reply, "Reply", preview, palette))
            .push(style::divider_h(palette));
    } else if let Some(edit_id) = app.main.composer.edit_target {
        let preview = app
            .main
            .composer
            .edit_original
            .as_deref()
            .map(|t| style::truncate_line(t, 56))
            .unwrap_or_else(|| format!("Message #{}", edit_id.0));
        stack_col = stack_col
            .push(context_strip(Icon::Edit, "Edit message", preview, palette))
            .push(style::divider_h(palette));
    }

    if !app.main.composer.attachments.is_empty() {
        let mut chips = Row::new()
            .spacing(6.0)
            .padding(Padding::from([6.0, 12.0]))
            .align_y(Alignment::Center);
        for (idx, att) in app.main.composer.attachments.items().iter().enumerate() {
            let name = att
                .path
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_else(|| "file".to_string());
            chips = chips.push(
                container(
                    row![
                        icon(Icon::Document, 14.0, accent),
                        text(style::truncate_line(&name, 18)).size(12),
                        button(icon(Icon::Close, 12.0, secondary))
                            .on_press(Message::RemoveAttachment(idx))
                            .padding(2.0)
                            .style(move |_, status| style::icon_button(&palette, status)),
                    ]
                    .spacing(6.0)
                    .align_y(Alignment::Center),
                )
                .padding(Padding::from([4.0, 8.0]))
                .style(move |_| {
                    container::Style::default()
                        .background(style::color(palette.colors.surface_alt))
                        .border(iced::Border::default().rounded(8.0))
                }),
            );
        }
        stack_col = stack_col.push(chips).push(style::divider_h(palette));
    }

    if let Some(error) = app.main.composer.error {
        stack_col = stack_col.push(
            container(
                text(error_text(app, error))
                    .size(12)
                    .color(style::color(palette.colors.status_error)),
            )
            .padding(Padding::from([4.0, 14.0]))
            .width(Fill),
        );
    }

    let online = app.main.chat_list.connection() == ConnectionState::Connected;
    let send_state = app.main.composer.send_button_state(online);
    let send_enabled = send_state == SendButtonState::Enabled;

    let attach_btn = button(icon(Icon::Attach, 20.0, secondary))
        .on_press(Message::PickAttachment)
        .padding(10.0)
        .style(move |_, status| style::icon_button(&palette, status));

    let input = text_input(
        &app.label(MessageKey::ComposerPlaceholder),
        &app.main.composer.text,
    )
    .on_input(Message::ComposerInput)
    .on_submit(Message::SendComposer)
    .padding(Padding::from([12.0, 6.0]))
    .size(palette.font_body as f32)
    .style(move |_, status| style::composer_input(&palette, status))
    .width(Fill);

    let send_tint = if send_enabled { accent } else { secondary };
    let send_btn = button(icon(Icon::Send, 20.0, send_tint))
        .on_press_maybe(send_enabled.then_some(Message::SendComposer))
        .padding(10.0)
        .style(move |_, status| style::send_circle_button(&palette, send_enabled, status));

    let mut bar = row![attach_btn, input]
        .spacing(4.0)
        .align_y(Alignment::Center)
        .width(Fill);

    if !online {
        bar = bar.push(
            text(app.label(MessageKey::ComposerOffline))
                .size(11)
                .color(secondary),
        );
    }
    bar = bar.push(send_btn);

    stack_col = stack_col.push(
        container(bar)
            .padding(Padding::from([4.0, 8.0]))
            .width(Fill),
    );

    container(stack_col)
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn context_strip<'a>(
    glyph: Icon,
    label: &'a str,
    preview: String,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let accent_bar = container(space())
        .width(Length::Fixed(3.0))
        .height(Length::Fixed(30.0))
        .style(move |_| {
            container::Style::default()
                .background(accent)
                .border(iced::Border::default().rounded(2.0))
        });

    container(
        row![
            icon(glyph, 18.0, accent),
            accent_bar,
            column![
                text(label)
                    .size(12)
                    .font(style::font_semibold())
                    .color(accent),
                text(preview).size(12).color(secondary),
            ]
            .spacing(1.0)
            .width(Fill),
            button(icon(Icon::Close, 16.0, secondary))
                .on_press(Message::CancelReplyOrEdit)
                .padding(6.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([6.0, 12.0]))
    .width(Fill)
    .into()
}
