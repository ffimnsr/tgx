//! Telegram Desktop active chat pane: docked 56px header, optional in-chat
//! search bar, chat canvas with left/right aligned asymmetric bubbles, floating
//! jump-to-bottom button, and docked borderless composer.

use iced::widget::{
    button, column, container, mouse_area, row, space, stack, text, text_input, Column, Row,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_core::api::ConnectionState;
use tgx_core::model::{Peer, PeerKind};
use tgx_desktop::composer::SendButtonState;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::layout::LayoutMode;
use tgx_desktop::message_list::ChatStatus;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::widgets::virtual_list;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::view::error_text;
use super::views_bots::composer_bot_overlays;
use super::views_calls;
use super::views_comments;
use super::views_context_menu::selection_action_bar;
use super::views_info;
use super::views_messages::{message_item, message_row_key};
use super::views_player::mini_player_bar;
use super::views_scheduled::{formatting_toolbar, schedule_picker_strip, scheduled_messages_panel};
use super::views_tools;
use super::{Desktop, Message};

pub(super) const CHAT_SEARCH_INPUT_ID: &str = "tgx-chat-search-input";

pub fn chat_pane<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    if app.main.comments.is_some() {
        return views_comments::comments_pane(state, app, palette);
    }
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
    if let Some(panel) = views_calls::group_call_panel(app, peer_id, palette) {
        pane = pane.push(panel);
        pane = pane.push(style::divider_h(palette));
    }

    if let Some(select_bar) = selection_action_bar(app, palette) {
        pane = pane.push(select_bar);
        pane = pane.push(style::divider_h(palette));
    }

    if app.main.header.search_open {
        pane = pane.push(in_chat_search_bar(app, palette));
        pane = pane.push(style::divider_h(palette));
    }

    if app.main.scheduled.panel_open {
        pane = pane.push(scheduled_messages_panel(app, peer_id, palette));
        pane = pane.push(style::divider_h(palette));
    }

    if let Some(player_bar) = mini_player_bar(state.player.snapshot(), palette) {
        pane = pane.push(player_bar);
        pane = pane.push(style::divider_h(palette));
    }

    let items = state.message_items();
    let history_area: Element<'_, Message> = if items.is_empty() {
        let empty_pill = container(
            text(super::chat_cache::chat_empty_placeholder(app))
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
        let revision = app.main.chat_pane.render_revision();
        let show_sender = app
            .main
            .chat_list
            .peer(peer_id)
            .is_some_and(|peer| matches!(peer.kind, PeerKind::Group | PeerKind::Supergroup));
        let list = virtual_list::view(
            state.message_scroll(),
            |index| message_row_key(items.get(index)),
            |index| message_item(state, items, index, app, palette, show_sender),
            Message::ScrollMessages,
            move |index, height| Message::RowHeightMeasured {
                peer_id,
                revision,
                index,
                height,
            },
            Message::ViewportHeightMeasured,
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

            let fab_widget: Element<'_, Message> = if app.main.header.unread_count > 0 {
                let badge = container(
                    text(app.main.header.unread_count.to_string())
                        .size(11)
                        .font(style::font_semibold())
                        .color(Color::WHITE),
                )
                .padding(Padding::from([2.0, 7.0]))
                .style(move |_| style_ui::unread_fab_badge(&palette));
                column![badge, fab]
                    .spacing(4.0)
                    .align_x(Alignment::Center)
                    .into()
            } else {
                fab.into()
            };

            message_stack_items.push(
                container(fab_widget)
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
    if let Some(peer) = app
        .main
        .chat_list
        .peer(peer_id)
        .filter(|peer| peer.is_unjoined_channel())
    {
        pane = pane.push(join_footer(app, peer, palette));
    } else if app.main.active_send_permissions().can_send_anything() {
        pane = pane.push(composer_area(app, palette));
    } else {
        pane = pane.push(read_only_footer(app, palette));
    }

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

    let show_wide_back = app.main.chat_back_target().is_some();
    if app.main.layout.mode == LayoutMode::Narrow || show_wide_back {
        let back_message = if show_wide_back {
            Message::ChatBack
        } else {
            Message::MainBack
        };
        header = header.push(
            button(icon(Icon::Back, 20.0, secondary))
                .on_press(back_message)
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
    let admin = app
        .main
        .community
        .admin
        .as_ref()
        .filter(|info| info.peer_id == peer_id);
    let avatar_path = app
        .main
        .header
        .avatar_path
        .as_deref()
        .or_else(|| peer.and_then(|p| p.avatar_ref.as_deref()));

    let avatar = style::avatar_widget(avatar_path, avatar_initials, avatar_color, 36.0, 13);

    let status_text = match app.main.header.status() {
        ChatStatus::Typing | ChatStatus::Online | ChatStatus::Offline => {
            views_info::peer_subtitle(app, peer, admin)
        }
        ChatStatus::Unknown => {
            if admin.and_then(|info| info.member_count).is_some() {
                views_info::peer_subtitle(app, peer, admin)
            } else {
                peer.and_then(|p| p.username.as_deref().map(|u| format!("@{u}")))
                    .unwrap_or_else(|| views_info::peer_subtitle(app, peer, admin))
            }
        }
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

    match peer.map(|peer| peer.kind) {
        Some(PeerKind::User) => {
            header = header.push(
                button(icon(Icon::Phone, 19.0, secondary))
                    .on_press(Message::StartCall {
                        peer_id,
                        video: false,
                    })
                    .padding(8.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            );
            header = header.push(
                button(icon(Icon::Video, 20.0, secondary))
                    .on_press(Message::StartCall {
                        peer_id,
                        video: true,
                    })
                    .padding(8.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            );
        }
        Some(PeerKind::Group | PeerKind::Supergroup) => {
            let in_call = app
                .main
                .calls
                .room(peer_id)
                .is_some_and(|room| room.loading || room.joined || room.is_active());
            let tint = if in_call { accent } else { secondary };
            header = header.push(
                button(icon(Icon::Phone, 19.0, tint))
                    .on_press(if in_call {
                        Message::ToggleGroupCallExpanded(peer_id)
                    } else {
                        Message::LoadGroupCall(peer_id)
                    })
                    .padding(8.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            );
        }
        _ => {}
    }

    let sched_tint = if app.main.scheduled.panel_open {
        accent
    } else {
        secondary
    };
    header = header.push(
        button(icon(Icon::Clock, 18.0, sched_tint))
            .on_press(Message::ToggleScheduledPanel)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );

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

    let menu_tint = if app.main.header.menu_open {
        accent
    } else {
        secondary
    };
    header = header.push(
        button(icon(Icon::MoreVert, 20.0, menu_tint))
            .on_press(Message::ToggleChatHeaderMenu)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );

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
            .id(iced::widget::Id::new(CHAT_SEARCH_INPUT_ID))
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

fn join_footer<'a>(app: &'a App, peer: &'a Peer, palette: ThemePalette) -> Element<'a, Message> {
    container(join_channel_actions(app, peer, palette))
        .padding(Padding::from([10.0, 16.0]))
        .width(Fill)
        .center_x(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

pub(super) fn join_channel_actions<'a>(
    app: &'a App,
    peer: &'a Peer,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let error = style::color(palette.colors.status_error);
    let membership = peer.membership();
    let loading = app
        .main
        .community
        .join_loading
        .filter(|(peer_id, _)| *peer_id == peer.id);
    let disabled = loading.is_some();
    let mut actions = Row::new().spacing(8.0).align_y(Alignment::Center);
    match peer.kind {
        PeerKind::Channel => {
            if !membership.joined {
                if membership.in_news {
                    actions = actions.push(join_button(
                        "Add to Chats",
                        peer.id,
                        false,
                        true,
                        disabled,
                        palette,
                    ));
                } else {
                    actions = actions.push(join_button(
                        "Join Channel",
                        peer.id,
                        false,
                        true,
                        disabled,
                        palette,
                    ));
                }
            }
            if !membership.in_news {
                actions = actions.push(join_button(
                    "Add to News",
                    peer.id,
                    true,
                    false,
                    disabled,
                    palette,
                ));
            }
        }
        PeerKind::Supergroup if !membership.joined => {
            let label = if membership.join_request {
                "Apply to Join Group"
            } else {
                "Join Group"
            };
            actions = actions.push(join_button(label, peer.id, false, true, disabled, palette));
        }
        _ => {}
    }
    if let Some((_, as_news)) = loading {
        actions = actions.push(
            text(if as_news {
                "Adding to News…"
            } else {
                "Joining…"
            })
            .size(12)
            .color(secondary),
        );
    }
    if app.main.community.join_error == Some(peer.id) {
        actions = actions.push(text("Could not join chat.").size(12).color(error));
    }
    actions.into()
}

fn join_button<'a>(
    label: &'a str,
    peer_id: tgx_core::model::PeerId,
    as_news: bool,
    primary: bool,
    disabled: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let button = button(text(label).size(12).font(style::font_medium()))
        .on_press_maybe((!disabled).then_some(Message::JoinChannel(peer_id, as_news)))
        .padding(Padding::from([7.0, 14.0]));
    if primary {
        button
            .style(move |_, status| style::primary_button(&palette, status))
            .into()
    } else {
        button
            .style(move |_, status| style::outline_button(&palette, status))
            .into()
    }
}

fn read_only_footer<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let channel_read_only = app
        .main
        .chat_pane
        .peer_id
        .and_then(|peer_id| app.main.chat_list.peer(peer_id))
        .is_some_and(|peer| peer.kind == PeerKind::Channel);
    let key = if channel_read_only {
        MessageKey::ComposerChannelReadOnly
    } else {
        MessageKey::ComposerRestricted
    };
    container(text(app.label(key)).size(12).color(secondary))
        .padding(Padding::from([12.0, 16.0]))
        .width(Fill)
        .center_x(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

fn composer_area<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    let permissions = app.main.composer.send_permissions;
    let mut stack_col = Column::new().width(Fill);

    if let Some(reply_id) = app.main.composer.reply_to {
        let preview = app
            .main
            .chat_pane
            .message(reply_id)
            .map(|m| style::truncate_line(&m.text, 56))
            .unwrap_or_else(|| format!("Message #{}", reply_id.0));
        stack_col = stack_col
            .push(context_strip(
                Icon::Reply,
                "Reply",
                preview,
                Some(Message::JumpTo(reply_id)),
                palette,
            ))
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
            .push(context_strip(
                Icon::Edit,
                "Edit message",
                preview,
                None,
                palette,
            ))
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
    if let Some(error) = app.main.voice.error() {
        stack_col = stack_col.push(
            container(
                text(error.to_string())
                    .size(12)
                    .color(style::color(palette.colors.status_error)),
            )
            .padding(Padding::from([4.0, 14.0]))
            .width(Fill),
        );
    }

    if let Some(autocomplete) = views_tools::autocomplete_popup(app, palette) {
        stack_col = stack_col.push(autocomplete);
    }

    if let Some(picker) = views_tools::picker_panel(app, palette) {
        stack_col = stack_col.push(picker);
    }

    if let Some(bot_ui) = composer_bot_overlays(app, palette) {
        stack_col = stack_col.push(bot_ui);
    }

    if app.main.scheduled.toolbar_open || app.main.composer.schedule_date.is_some() {
        stack_col = stack_col
            .push(formatting_toolbar(app, palette))
            .push(style::divider_h(palette));
    }

    if app.main.scheduled.picker_open {
        stack_col = stack_col
            .push(schedule_picker_strip(app, palette))
            .push(style::divider_h(palette));
    }

    let online = app.main.chat_list.connection() == ConnectionState::Connected;
    if app.main.voice.is_recording() {
        stack_col = stack_col.push(voice_recording_strip(app, palette));
        return container(stack_col)
            .width(Fill)
            .style(move |_| style::surface(&palette))
            .into();
    }

    let send_state = app.main.composer.send_button_state(online);
    let send_enabled = send_state == SendButtonState::Enabled;

    let voice_tint = if app.main.voice.is_active() {
        accent
    } else {
        secondary
    };
    let voice_btn = button(icon(Icon::Mic, 19.0, voice_tint))
        .on_press_maybe(
            permissions
                .can_send_media
                .then_some(Message::ToggleVoiceRecording),
        )
        .padding(8.0)
        .style(move |_, status| style::icon_button(&palette, status));

    let attach_btn = button(icon(Icon::Attach, 20.0, secondary))
        .on_press_maybe(
            permissions
                .can_send_media
                .then_some(Message::PickAttachment),
        )
        .padding(10.0)
        .style(move |_, status| style::icon_button(&palette, status));

    let picker_tint = if app.main.tools.picker.open {
        accent
    } else {
        secondary
    };
    let emoji_btn = button(icon(Icon::Smile, 20.0, picker_tint))
        .on_press(Message::ToggleEmojiPicker)
        .padding(8.0)
        .style(move |_, status| style::icon_button(&palette, status));

    let fmt_tint = if app.main.scheduled.toolbar_open {
        accent
    } else {
        secondary
    };
    let fmt_btn = button(
        text("Aa")
            .size(13)
            .font(style::font_semibold())
            .color(fmt_tint),
    )
    .on_press(Message::ToggleFormattingToolbar)
    .padding(Padding::from([8.0, 8.0]))
    .style(move |_, status| style::icon_button(&palette, status));

    let schedule_tint =
        if app.main.scheduled.picker_open || app.main.composer.schedule_date.is_some() {
            accent
        } else {
            secondary
        };
    let schedule_btn = button(icon(Icon::Clock, 18.0, schedule_tint))
        .on_press(Message::ToggleSchedulePicker)
        .padding(8.0)
        .style(move |_, status| style::icon_button(&palette, status));

    let is_channel = app
        .main
        .chat_pane
        .peer_id
        .and_then(|id| app.main.chat_list.peer(id))
        .is_some_and(|p| p.kind == PeerKind::Channel);
    let placeholder = if is_channel {
        "Broadcast a message...".to_string()
    } else {
        app.label(MessageKey::ComposerPlaceholder)
    };

    let mut input = text_input(&placeholder, &app.main.composer.text)
        .padding(Padding::from([12.0, 6.0]))
        .size(palette.font_body as f32)
        .style(move |_, status| style::composer_input(&palette, status))
        .width(Fill);
    if permissions.can_send_text {
        input = input
            .on_input(Message::ComposerInput)
            .on_submit(Message::SendComposer);
    }

    let send_tint = if send_enabled { accent } else { secondary };
    let send_btn = button(icon(Icon::Send, 20.0, send_tint))
        .on_press_maybe(send_enabled.then_some(Message::SendComposer))
        .padding(10.0)
        .style(move |_, status| style::send_circle_button(&palette, send_enabled, status));

    let mut bar = row![
        attach_btn,
        input,
        fmt_btn,
        schedule_btn,
        emoji_btn,
        voice_btn
    ]
    .spacing(2.0)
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
    open: Option<Message>,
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

    let info: Element<'a, Message> = row![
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
    ]
    .spacing(10.0)
    .align_y(Alignment::Center)
    .width(Fill)
    .into();

    let info = match open {
        Some(message) => mouse_area(info)
            .on_press(message)
            .interaction(iced::mouse::Interaction::Pointer)
            .into(),
        None => info,
    };

    container(
        row![
            info,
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

fn voice_recording_strip<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    let error = style::color(palette.colors.status_error);
    let bars = app.main.voice.display_bars();
    let waveform = tgx_desktop::widgets::waveform::waveform(
        bars.clone(),
        1.0,
        accent,
        Color { a: 0.35, ..accent },
        220.0,
        26.0,
    );
    let mut strip = row![
        container(icon(Icon::Mic, 18.0, accent))
            .center_x(Length::Fixed(32.0))
            .center_y(Length::Fixed(32.0))
            .style(move |_| style::avatar_circle(palette.colors.accent, 32.0)),
        text(app.main.voice.elapsed_label())
            .size(13)
            .font(style::font_semibold())
            .color(secondary),
        waveform,
        space().width(Fill),
        button(icon(Icon::Close, 17.0, secondary))
            .on_press(Message::CancelVoiceRecording)
            .padding(8.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        button(icon(Icon::Stop, 18.0, Color::WHITE))
            .on_press(Message::FinishVoiceRecording)
            .padding(10.0)
            .style(move |_, status| style::send_circle_button(&palette, true, status)),
    ]
    .spacing(8.0)
    .align_y(Alignment::Center)
    .padding(Padding::from([8.0, 12.0]))
    .width(Fill);
    if let Some(message) = app.main.voice.error() {
        strip = strip.push(text(message).size(11).color(error));
    }
    container(strip)
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}
