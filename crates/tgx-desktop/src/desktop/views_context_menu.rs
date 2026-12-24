//! Message selection bar, right-click message context menu, read-only
//! selectable text modal (mouse drag + Ctrl+C), forward chat picker, and delete
//! confirmation dialog for `CHAT-04`.

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, text_editor, Column,
};
use iced::{Alignment, Border, Element, Fill, Length, Padding};

use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::MessageContextAction;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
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

/// Floating message context menu overlay triggered by right-clicking a bubble
/// (or pressing its `⋯` button).
pub fn message_context_menu_overlay<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let menu = app.main.chat_pane.context_menu.as_ref()?;
    let msg_id = menu.message_id;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let danger = style::color(palette.colors.status_error);

    let preview = app
        .main
        .chat_pane
        .message(msg_id)
        .map(|m| {
            let trimmed = m.text.trim();
            if trimmed.is_empty() {
                format!("Message #{}", msg_id.0)
            } else {
                style::truncate_line(trimmed, 34)
            }
        })
        .unwrap_or_else(|| format!("Message #{}", msg_id.0));

    let has_text = app
        .main
        .chat_pane
        .message(msg_id)
        .is_some_and(|m| !m.text.trim().is_empty());

    let mut items = Column::new().spacing(2.0).width(Fill);
    items = items
        .push(
            container(
                row![
                    text(preview)
                        .size(12)
                        .font(style::font_medium())
                        .color(secondary)
                        .width(Fill),
                    button(icon(Icon::Close, 14.0, secondary))
                        .on_press(Message::CloseMessageContextMenu)
                        .padding(2.0)
                        .style(move |_, status| style::icon_button(&palette, status)),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .padding(Padding::from([4.0, 10.0])),
        )
        .push(style::divider_h(palette));

    if has_text {
        items = items.push(
            button(
                row![
                    icon(Icon::Edit, 15.0, secondary),
                    text("Select Text...").size(13).color(primary),
                    space().width(Fill),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::OpenSelectText(msg_id))
            .padding(Padding::from([8.0, 12.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
        items = items.push(
            button(
                row![
                    icon(Icon::Globe, 15.0, secondary),
                    text("Translate message").size(13).color(primary),
                    space().width(Fill),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::TranslateSelected(msg_id))
            .padding(Padding::from([8.0, 12.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    if app.message_link(msg_id).is_some() {
        items = items.push(
            button(
                row![
                    icon(Icon::Document, 15.0, secondary),
                    text("Copy Message Link").size(13).color(primary),
                    space().width(Fill),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::CopyMessageLink(msg_id))
            .padding(Padding::from([8.0, 12.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    if app
        .main
        .chat_pane
        .message(msg_id)
        .and_then(tgx_desktop::tools::message_url)
        .is_some()
    {
        items = items.push(
            button(
                row![
                    icon(Icon::Globe, 15.0, accent),
                    text("Open Instant View").size(13).color(primary),
                    space().width(Fill),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::OpenInstantView(msg_id))
            .padding(Padding::from([8.0, 12.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    for item in &menu.items {
        if !item.enabled {
            continue;
        }
        let action = item.action;
        let label = app.label(item.label_key);
        let is_delete = action == MessageContextAction::Delete;
        let tint = if is_delete { danger } else { secondary };
        let text_color = if is_delete { danger } else { primary };
        let glyph = match action {
            MessageContextAction::Copy => Icon::Document,
            MessageContextAction::Reply => Icon::Reply,
            MessageContextAction::Edit => Icon::Edit,
            MessageContextAction::Forward => Icon::Send,
            MessageContextAction::Delete => Icon::Close,
            MessageContextAction::Download => Icon::Download,
            MessageContextAction::Select => Icon::Check,
        };
        items = items.push(
            button(
                row![
                    icon(glyph, 15.0, tint),
                    text(label).size(13).color(text_color),
                    space().width(Fill),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::RunMessageContextAction(msg_id, action))
            .padding(Padding::from([8.0, 12.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    let card = container(items)
        .width(Length::Fixed(248.0))
        .padding(Padding::from([6.0, 4.0]))
        .style(move |_| style::modal_card(&palette));

    Some(centered_overlay(
        card.into(),
        Message::CloseMessageContextMenu,
        palette,
    ))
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
