//! Message selection bar, right-click message context menu, read-only
//! selectable text modal (mouse drag + Ctrl+C), forward chat picker, and delete
//! confirmation dialog for `CHAT-04`.

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, text_editor,
    Column, Row,
};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding};

use tgx_core::model::PeerKind;
use tgx_core::session::unix_timestamp;
use tgx_desktop::chat_list::{dialog_is_muted, ChatContextAction};
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::MessageContextAction;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::style_ui;
use super::views_bubble_ui;
use super::{Desktop, Message};

/// Docked top action bar shown in `CHAT-04` when multi-message selection mode
/// is active (`Copy`, `Forward`, `Delete`, `Cancel`).
pub fn selection_action_bar<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    if !app.main.chat_pane.selection.active {
        return None;
    }
    let count = app.main.chat_pane.selection.selected_count();
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let bar = row![
        text(format!("{count} selected"))
            .size(13)
            .font(style::font_semibold())
            .color(accent),
        space().width(Fill),
        button(text("Copy").size(12).font(style::font_semibold()))
            .on_press(Message::CopySelectedMessages)
            .padding(Padding::from([5.0, 12.0]))
            .style(move |_, status| style::primary_button(&palette, status)),
        button(text("Forward").size(12))
            .on_press(Message::ForwardSelectedMessages)
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        button(text("Delete").size(12))
            .on_press(Message::DeleteSelectedMessages)
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| style::danger_button(&palette, status)),
        button(icon(Icon::Close, 16.0, secondary))
            .on_press(Message::ExitMessageSelection)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(8.0)
    .align_y(Alignment::Center)
    .width(Fill);

    Some(
        container(bar)
            .padding(Padding::from([6.0, 14.0]))
            .width(Fill)
            .style(move |_| style::surface(&palette))
            .into(),
    )
}

/// Floating Telegram Desktop message context menu triggered by right-clicking
/// a bubble: transparent backdrop, floating quick-reactions pill directly above
/// the menu card, and cursor-anchored positioning clamped inside the viewport.
pub fn message_context_menu_overlay<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let menu = app.main.chat_pane.context_menu.as_ref()?;
    let msg_id = menu.message_id;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let danger = style::color(palette.colors.status_error);

    let msg = app.main.chat_pane.message(msg_id);
    let has_text = msg.is_some_and(|m| !m.text.trim().is_empty());
    let has_link = app.message_link(msg_id).is_some();
    let has_instant_view = msg.and_then(tgx_desktop::tools::message_url).is_some();
    let is_channel = app
        .main
        .chat_pane
        .peer_id
        .and_then(|id| app.main.chat_list.peer(id))
        .is_some_and(|p| p.kind == PeerKind::Channel);

    let enabled = |action: MessageContextAction| -> bool {
        menu.items
            .iter()
            .any(|item| item.action == action && item.enabled)
    };

    let mut items = Column::new().spacing(1.0).width(Fill);

    if enabled(MessageContextAction::Reply) {
        items = items.push(ctx_row(
            Icon::Reply,
            app.label(MessageKey::MainActionReply),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Reply),
            secondary,
            primary,
            palette,
        ));
    }
    if enabled(MessageContextAction::Edit) {
        items = items.push(ctx_row(
            Icon::Edit,
            app.label(MessageKey::MainActionEdit),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Edit),
            secondary,
            primary,
            palette,
        ));
    }
    if enabled(MessageContextAction::Download) {
        items = items.push(ctx_row(
            Icon::Download,
            "Save As...".to_string(),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Download),
            secondary,
            primary,
            palette,
        ));
    }
    if enabled(MessageContextAction::Copy) {
        items = items.push(ctx_row(
            Icon::Copy,
            app.label(MessageKey::MainActionCopy),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Copy),
            secondary,
            primary,
            palette,
        ));
    }
    if let Some(message) = msg.filter(|message| message.id.0 > 0 && message.service.is_none()) {
        let bookmarked = app.is_message_bookmarked(message.peer_id, msg_id);
        items = items.push(ctx_row(
            Icon::Bookmark,
            if bookmarked {
                "Remove bookmark".to_string()
            } else {
                "Bookmark".to_string()
            },
            Message::ToggleBookmark(msg_id),
            if bookmarked {
                style::color(palette.colors.accent)
            } else {
                secondary
            },
            primary,
            palette,
        ));
    }
    if has_text {
        items = items.push(ctx_row(
            Icon::Document,
            "Select Text...".to_string(),
            Message::OpenSelectText(msg_id),
            secondary,
            primary,
            palette,
        ));
        items = items.push(ctx_row(
            Icon::Globe,
            "Translate".to_string(),
            Message::TranslateSelected(msg_id),
            secondary,
            primary,
            palette,
        ));
    }
    if has_link {
        let link_label = if is_channel {
            "Copy Post Link"
        } else {
            "Copy Message Link"
        };
        items = items.push(ctx_row(
            Icon::Link,
            link_label.to_string(),
            Message::CopyMessageLink(msg_id),
            secondary,
            primary,
            palette,
        ));
    }
    if has_instant_view {
        items = items.push(ctx_row(
            Icon::Info,
            "Open Instant View".to_string(),
            Message::OpenInstantView(msg_id),
            secondary,
            primary,
            palette,
        ));
    }
    if enabled(MessageContextAction::Forward) {
        items = items.push(ctx_row(
            Icon::Share,
            app.label(MessageKey::MainActionForward),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Forward),
            secondary,
            primary,
            palette,
        ));
    }
    if enabled(MessageContextAction::Delete) {
        items = items.push(ctx_row(
            Icon::Trash,
            app.label(MessageKey::MainActionDelete),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Delete),
            danger,
            danger,
            palette,
        ));
    }
    if enabled(MessageContextAction::Select) {
        items = items.push(ctx_row(
            Icon::Check,
            app.label(MessageKey::MainActionSelect),
            Message::RunMessageContextAction(msg_id, MessageContextAction::Select),
            secondary,
            primary,
            palette,
        ));
    }

    let menu_card = container(items)
        .width(Length::Fixed(214.0))
        .padding(Padding::from([6.0, 0.0]))
        .style(move |_| style::modal_card(&palette));

    let mut popup_col = Column::new().spacing(6.0);
    let mut y_offset = 0.0;
    if msg_id.0 > 0 {
        let mut pill_row = Row::new().spacing(2.0).align_y(Alignment::Center);
        for reaction in app.main.community.reaction_choices().into_iter().take(6) {
            let label = reaction.label();
            pill_row = pill_row.push(
                button(text(label).size(18).color(primary))
                    .on_press(Message::PickReaction(msg_id, reaction))
                    .padding(Padding::from([4.0, 6.0]))
                    .style(move |_, status| style::icon_button(&palette, status)),
            );
        }
        pill_row = pill_row.push(
            button(icon(Icon::ChevronDown, 15.0, secondary))
                .on_press(Message::OpenReactionPicker(msg_id))
                .padding(6.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
        let pill = container(pill_row)
            .padding(Padding::from([4.0, 8.0]))
            .style(move |_| {
                let mut st = style::modal_card(&palette);
                st.border = st.border.rounded(22.0);
                st
            });
        popup_col = popup_col.push(pill);
        y_offset = 50.0;
    }
    popup_col = popup_col.push(menu_card);

    let backdrop = mouse_area(container(space()).width(Fill).height(Fill))
        .on_press(Message::CloseMessageContextMenu);

    let anchored = views_bubble_ui::anchored_popup(menu.anchor, y_offset, popup_col);
    Some(stack![backdrop, anchored].width(Fill).height(Fill).into())
}

fn ctx_row<'a>(
    glyph: Icon,
    label: String,
    on_press: Message,
    icon_tint: Color,
    text_color: Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    button(
        row![
            icon(glyph, 17.0, icon_tint),
            text(label).size(13).color(text_color),
            space().width(Fill),
        ]
        .spacing(14.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(on_press)
    .padding(Padding::from([8.0, 14.0]))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

fn ctx_submenu_row<'a>(
    glyph: Icon,
    label: String,
    on_press: Message,
    icon_tint: Color,
    text_color: Color,
    palette: ThemePalette,
) -> Element<'a, Message> {
    button(
        row![
            icon(glyph, 17.0, icon_tint),
            text(label).size(13).color(text_color),
            space().width(Fill),
            icon(Icon::ChevronRight, 14.0, icon_tint),
        ]
        .spacing(14.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(on_press)
    .padding(Padding::from([8.0, 14.0]))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}

/// Right-click context menu for a chat-list row, matching Telegram Desktop's
/// row menu: open in new window, archive, pin/unpin, mute/unmute, mark
/// read/unread, add to folder, and leave group/channel.
pub fn chat_list_context_menu_overlay<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let menu = app.main.chat_list_menu.as_ref()?;
    let peer_id = menu.peer_id;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let danger = style::color(palette.colors.status_error);

    let dialog = app.main.chat_list.dialog(peer_id);
    let peer = app.main.chat_list.peer(peer_id);
    let pinned = dialog.is_some_and(|dialog| dialog.pinned);
    let muted = dialog.is_some_and(|dialog| dialog_is_muted(dialog, unix_timestamp() as i64));
    let unread = dialog.is_some_and(|dialog| dialog.unread_count > 0);
    let is_group = peer.is_some_and(|peer| {
        matches!(
            peer.kind,
            PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
        )
    });
    let is_channel = peer.is_some_and(|peer| peer.kind == PeerKind::Channel);
    let joined = peer.is_none_or(|peer| !peer.is_unjoined_channel());

    let mut items = Column::new().spacing(1.0).width(Fill);
    items = items.push(ctx_row(
        Icon::Window,
        app.label(MessageKey::MainActionOpenInNewWindow),
        Message::OpenChatInNewWindow(peer_id),
        secondary,
        primary,
        palette,
    ));
    items = items.push(style::divider_h(palette));
    items = items.push(ctx_row(
        Icon::Archive,
        app.label(MessageKey::MainActionArchive),
        Message::RunChatContextAction(peer_id, ChatContextAction::Archive),
        secondary,
        primary,
        palette,
    ));
    items = items.push(ctx_row(
        Icon::Pin,
        app.label(if pinned {
            MessageKey::MainActionUnpin
        } else {
            MessageKey::MainActionPin
        }),
        Message::RunChatContextAction(peer_id, ChatContextAction::Pin),
        secondary,
        primary,
        palette,
    ));
    items = items.push(ctx_row(
        Icon::Mute,
        app.label(if muted {
            MessageKey::MainActionUnmute
        } else {
            MessageKey::MainActionMute
        }),
        Message::RunChatContextAction(peer_id, ChatContextAction::Mute),
        secondary,
        primary,
        palette,
    ));
    let (mark_action, mark_label) = if unread {
        (ChatContextAction::MarkRead, MessageKey::MainActionMarkRead)
    } else {
        (
            ChatContextAction::MarkUnread,
            MessageKey::MainActionMarkUnread,
        )
    };
    items = items.push(ctx_row(
        Icon::Comment,
        app.label(mark_label),
        Message::RunChatContextAction(peer_id, mark_action),
        secondary,
        primary,
        palette,
    ));
    let folder_items = app.main.chat_list.folder_menu_items(peer_id);
    let account = app.bookmark_account_key();
    let local_folders = app.active_local_folders();
    let has_folder_choices = !folder_items.is_empty() || !local_folders.is_empty();
    if has_folder_choices {
        items = items.push(ctx_submenu_row(
            Icon::Folder,
            "Add to folder".to_string(),
            Message::ToggleChatListFolderSubmenu,
            secondary,
            primary,
            palette,
        ));
    }
    if is_group && joined {
        items = items.push(style::divider_h(palette));
        let leave_label = if is_channel {
            MessageKey::MainActionLeaveChannel
        } else {
            MessageKey::MainActionLeaveGroup
        };
        items = items.push(ctx_row(
            Icon::Logout,
            app.label(leave_label),
            Message::RunChatContextAction(peer_id, ChatContextAction::LeaveChat),
            danger,
            danger,
            palette,
        ));
    }

    let card = container(items)
        .width(Length::Fixed(248.0))
        .padding(Padding::from([6.0, 0.0]))
        .style(move |_| style::modal_card(&palette));
    let content: Element<'a, Message> = if menu.folder_menu_open && has_folder_choices {
        let accent = style::color(palette.colors.accent);
        let mut folders = Column::new().spacing(1.0).width(Fill);
        for item in &folder_items {
            let label = match &item.emoticon {
                Some(emoticon) if !emoticon.is_empty() => format!("{emoticon} {}", item.title),
                _ => item.title.clone(),
            };
            let check: Element<'a, Message> = if item.checked {
                icon(Icon::Check, 16.0, accent).into()
            } else {
                space().width(Length::Fixed(16.0)).into()
            };
            folders = folders.push(
                button(
                    row![
                        check,
                        text(label).size(13).color(primary),
                        space().width(Fill),
                    ]
                    .spacing(8.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
                )
                .on_press(Message::ToggleChatListFolder(peer_id, item.folder_id))
                .padding(Padding::from([8.0, 10.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, false, status)),
            );
        }
        for folder in local_folders {
            let checked = app.local_folders.contains(&account, folder.id, peer_id);
            let check: Element<'a, Message> = if checked {
                icon(Icon::Check, 16.0, accent).into()
            } else {
                space().width(Length::Fixed(16.0)).into()
            };
            folders = folders.push(
                button(
                    row![
                        check,
                        text(style::truncate_line(&folder.name, 20))
                            .size(13)
                            .color(primary),
                        text("Local")
                            .size(9)
                            .font(style::font_semibold())
                            .color(accent),
                        space().width(Fill),
                    ]
                    .spacing(6.0)
                    .align_y(Alignment::Center)
                    .width(Fill),
                )
                .on_press(Message::ToggleChatListLocalFolder(peer_id, folder.id))
                .padding(Padding::from([8.0, 10.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, false, status)),
            );
        }
        let submenu = container(folders)
            .width(Length::Fixed(224.0))
            .padding(Padding::from([6.0, 0.0]))
            .style(move |_| style::modal_card(&palette));
        // Align the submenu with the "Add to folder" row (5 rows + divider
        // + spacing, plus the main card's 6px top padding).
        row![
            card,
            container(submenu).padding(Padding {
                top: 177.0,
                right: 0.0,
                bottom: 0.0,
                left: 0.0,
            }),
        ]
        .spacing(4.0)
        .align_y(Alignment::Start)
        .into()
    } else {
        card.into()
    };

    let backdrop = mouse_area(container(space()).width(Fill).height(Fill))
        .on_press(Message::CloseChatListContextMenu);
    let anchored = views_bubble_ui::anchored_popup(menu.anchor, 0.0, content);
    Some(stack![backdrop, anchored].width(Fill).height(Fill).into())
}

/// Telegram Desktop chat header `⋮` overflow dropdown menu.
pub fn chat_header_menu_overlay<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    if !app.main.header.menu_open {
        return None;
    }
    let peer_id = app.main.chat_pane.peer_id?;
    let peer = app.main.chat_list.peer(peer_id);
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let danger = style::color(palette.colors.status_error);
    let is_group = peer.is_some_and(|p| {
        matches!(
            p.kind,
            PeerKind::Group | PeerKind::Supergroup | PeerKind::Channel
        )
    });
    let is_channel = peer.is_some_and(|p| p.kind == PeerKind::Channel);
    let joined = peer.is_none_or(|p| !p.is_unjoined_channel());

    let mut items = Column::new().spacing(1.0).width(Fill);
    if !app.window_role.is_detached_chat() {
        items = items.push(ctx_row(
            Icon::Window,
            "Open in New Window".to_string(),
            Message::OpenChatInNewWindow(peer_id),
            secondary,
            primary,
            palette,
        ));
    }
    items = items.push(ctx_row(
        Icon::InfoSidebar,
        if app.main.info_panel.is_some() {
            "Hide Chat Info".to_string()
        } else {
            "Show Chat Info".to_string()
        },
        Message::ToggleInfoPanel,
        secondary,
        primary,
        palette,
    ));
    items = items.push(ctx_row(
        Icon::Clock,
        "Scheduled Messages".to_string(),
        Message::ToggleScheduledPanel,
        secondary,
        primary,
        palette,
    ));
    if app.main.chat_pane.has_more_older {
        items = items.push(ctx_row(
            Icon::Refresh,
            "Load Earlier Messages".to_string(),
            Message::LoadOlder,
            secondary,
            primary,
            palette,
        ));
    }
    if is_group && joined {
        items = items.push(style::divider_h(palette));
        let leave_label = if is_channel {
            "Leave channel"
        } else {
            "Leave group"
        };
        items = items.push(
            button(
                row![
                    icon(Icon::Logout, 17.0, danger),
                    text(leave_label).size(13).color(danger),
                    space().width(Fill),
                ]
                .spacing(14.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::AdminLeave)
            .padding(Padding::from([8.0, 14.0]))
            .width(Fill)
            .style(move |_, status| style_ui::info_danger_row(&palette, status)),
        );
    }

    let card = container(items)
        .width(Length::Fixed(218.0))
        .padding(Padding::from([6.0, 0.0]))
        .style(move |_| style::modal_card(&palette));

    let right_margin = if app.main.info_panel.is_some()
        && app.main.layout.info_panel == tgx_desktop::layout::InfoPanelPlacement::Side
    {
        style::INFO_PANEL_WIDTH + 14.0
    } else {
        14.0
    };

    let backdrop = mouse_area(container(space()).width(Fill).height(Fill))
        .on_press(Message::CloseChatHeaderMenu);
    let positioned = container(card)
        .width(Fill)
        .height(Fill)
        .align_top(Fill)
        .align_right(Fill)
        .padding(Padding {
            top: style::HEADER_HEIGHT + 4.0,
            right: right_margin,
            bottom: 12.0,
            left: 12.0,
        });
    Some(stack![backdrop, positioned].width(Fill).height(Fill).into())
}

/// Read-only selectable text inspector using `iced::widget::text_editor` so
/// users can drag-select any substring, double-click words, or press Ctrl+C.
pub fn select_text_modal<'a>(
    state: &'a Desktop,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let (_, content) = state.select_text_editor.as_ref()?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let has_selection = content.selection().is_some();

    let editor = text_editor(content)
        .on_action(Message::SelectTextEditorAction)
        .height(Length::Fixed(220.0))
        .padding(Padding::from([10.0, 12.0]))
        .size(palette.font_body as f32);

    let modal = container(
        column![
            row![
                text("Select & Copy Text")
                    .size(16)
                    .font(style::font_semibold())
                    .color(primary),
                space().width(Fill),
                button(icon(Icon::Close, 16.0, secondary))
                    .on_press(Message::CloseSelectText)
                    .padding(4.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            ]
            .align_y(Alignment::Center)
            .width(Fill),
            text("Drag to highlight any part of this message, or press Ctrl+C.")
                .size(12)
                .color(secondary),
            container(editor)
                .width(Fill)
                .style(move |_| container::Style {
                    background: Some(iced::Background::Color(style::color(
                        palette.colors.surface_alt,
                    ))),
                    border: Border {
                        color: style::color(palette.colors.border),
                        width: 1.0,
                        radius: 8.0.into(),
                    },
                    ..Default::default()
                }),
            row![
                space().width(Fill),
                button(text("Copy All").size(13))
                    .on_press(Message::CopyAllTextModal)
                    .padding(Padding::from([8.0, 14.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(
                    text(if has_selection {
                        "Copy Selection"
                    } else {
                        "Copy"
                    })
                    .size(13)
                    .font(style::font_semibold()),
                )
                .on_press(Message::CopySelectedTextModal)
                .padding(Padding::from([8.0, 16.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        ]
        .spacing(12.0)
        .width(Fill),
    )
    .width(Length::Fixed(460.0))
    .padding(20.0)
    .style(move |_| style::modal_card(&palette));

    Some(centered_overlay(
        modal.into(),
        Message::CloseSelectText,
        palette,
    ))
}

/// Target chat picker modal for forwarding one or more messages.
pub fn forward_picker_modal<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let ids = state.forward_message_ids.as_ref()?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let mut list = Column::new().spacing(4.0).width(Fill);
    for &peer_id in app.main.chat_list.peer_ids().iter().take(40) {
        let name = app
            .main
            .chat_list
            .peer(peer_id)
            .map(|p| p.display_name.clone())
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| format!("Chat {}", peer_id.0));
        list = list.push(
            button(
                row![
                    text(style::truncate_line(&name, 34))
                        .size(13)
                        .font(style::font_medium())
                        .color(primary),
                    space().width(Fill),
                ]
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::ConfirmForwardTo(peer_id))
            .padding(Padding::from([8.0, 10.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    let modal = container(
        column![
            row![
                text(format!("Forward {} message(s) to...", ids.len()))
                    .size(16)
                    .font(style::font_semibold())
                    .color(primary),
                space().width(Fill),
                button(icon(Icon::Close, 16.0, secondary))
                    .on_press(Message::CancelForwardPicker)
                    .padding(4.0)
                    .style(move |_, status| style::icon_button(&palette, status)),
            ]
            .align_y(Alignment::Center)
            .width(Fill),
            scrollable(list).height(Length::Fixed(260.0)).width(Fill),
        ]
        .spacing(12.0)
        .width(Fill),
    )
    .width(Length::Fixed(360.0))
    .padding(18.0)
    .style(move |_| style::modal_card(&palette));

    Some(centered_overlay(
        modal.into(),
        Message::CancelForwardPicker,
        palette,
    ))
}

/// Delete confirmation modal bound to `app.main.chat_pane.pending_delete`.
pub fn delete_confirm_modal<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let pending = app.main.chat_pane.pending_delete.as_ref()?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let count = pending.message_ids.len();

    let modal = container(
        column![
            text(app.label(MessageKey::MainDeleteConfirm))
                .size(17)
                .font(style::font_semibold())
                .color(primary),
            text(format!("Delete {count} selected message(s)?"))
                .size(13)
                .color(secondary),
            row![
                space().width(Fill),
                button(text(app.label(MessageKey::Cancel)).size(13))
                    .on_press(Message::CancelDeleteMessages)
                    .padding(Padding::from([8.0, 14.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text(app.label(MessageKey::MainActionDelete)).size(13))
                    .on_press(Message::ConfirmDeleteMessages)
                    .padding(Padding::from([8.0, 16.0]))
                    .style(move |_, status| style::danger_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        ]
        .spacing(14.0)
        .width(Fill),
    )
    .width(Length::Fixed(340.0))
    .padding(20.0)
    .style(move |_| style::modal_card(&palette));

    Some(centered_overlay(
        modal.into(),
        Message::CancelDeleteMessages,
        palette,
    ))
}

fn centered_overlay<'a>(
    card: Element<'a, Message>,
    on_dismiss: Message,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(on_dismiss);

    let fg = container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .padding(16.0);

    stack![backdrop, fg].width(Fill).height(Fill).into()
}
