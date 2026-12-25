//! UI widgets for inline bot keyboards, reply keyboards, bot slash commands,
//! and `@bot` inline query results (TD-410).

use iced::widget::{button, column, container, row, scrollable, space, text, Column, Row};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding};

use tgx_core::model::{BotCommand, InlineBotResults, KeyboardButton, MessageId, PeerId};
use tgx_desktop::theme::ThemePalette;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

/// Inline keyboard button rows rendered directly beneath a bot message bubble.
pub fn inline_keyboard_view<'a>(
    peer_id: PeerId,
    message_id: MessageId,
    rows: &'a [Vec<KeyboardButton>],
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let mut grid = Column::new().spacing(4.0).width(Fill);

    for btn_row in rows {
        let mut r = Row::new().spacing(4.0).width(Fill);
        for btn in btn_row {
            let label = btn.label().to_string();
            let msg = match btn {
                KeyboardButton::Callback { data, .. } => Message::PressInlineCallback {
                    peer_id,
                    message_id,
                    data: data.clone(),
                },
                KeyboardButton::Url { url, .. } => Message::OpenBotUrl(url.clone()),
                KeyboardButton::SwitchInline { query, .. } => {
                    Message::SwitchInlineQuery(query.clone())
                }
                KeyboardButton::Text { text: value } => Message::PressReplyKey(value.clone()),
            };
            let suffix = match btn {
                KeyboardButton::Url { .. } => " ↗",
                KeyboardButton::SwitchInline { .. } => " ↪",
                _ => "",
            };
            r = r.push(
                button(
                    container(
                        text(format!("{label}{suffix}"))
                            .size(12)
                            .font(style::font_medium())
                            .color(primary),
                    )
                    .center_x(Fill)
                    .width(Fill),
                )
                .on_press(msg)
                .padding(Padding::from([7.0, 10.0]))
                .width(Fill)
                .style(move |_, status| style::bubble_inline_button(&palette, status)),
            );
        }
        grid = grid.push(r);
    }

    container(grid)
        .padding(Padding::from([4.0, 0.0]))
        .width(Fill)
        .into()
}

/// Custom bot reply keyboard rendered above the composer.
pub fn reply_keyboard_view<'a>(
    rows: &'a [Vec<KeyboardButton>],
    palette: ThemePalette,
) -> Element<'a, Message> {
    let secondary = style::color(palette.colors.text_secondary);
    let mut col = Column::new().spacing(4.0).width(Fill);

    let header = row![
        text("Bot Keyboard")
            .size(11)
            .font(style::font_semibold())
            .color(secondary),
        space().width(Fill),
        button(icon(Icon::Close, 13.0, secondary))
            .on_press(Message::DismissReplyKeyboard)
            .padding(2.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .align_y(Alignment::Center)
    .width(Fill);
    col = col.push(header);

    for btn_row in rows {
        let mut r = Row::new().spacing(6.0).width(Fill);
        for btn in btn_row {
            let label = btn.label().to_string();
            r = r.push(
                button(
                    container(text(label.clone()).size(13).font(style::font_medium()))
                        .center_x(Fill)
                        .width(Fill),
                )
                .on_press(Message::PressReplyKey(label))
                .padding(Padding::from([8.0, 10.0]))
                .width(Fill)
                .style(move |_, status| style::secondary_button(&palette, status)),
            );
        }
        col = col.push(r);
    }

    container(col)
        .padding(Padding::from([6.0, 12.0]))
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

/// Autocomplete popup for bot `/` commands above the composer.
pub fn bot_commands_popup<'a>(
    commands: Vec<&'a BotCommand>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let mut list = Column::new().spacing(2.0).width(Fill);
    for cmd in commands {
        let cmd_name = cmd.command.clone();
        let item = button(
            row![
                text(format!("/{}", cmd.command))
                    .size(13)
                    .font(style::font_semibold())
                    .color(accent),
                text(style::truncate_line(&cmd.description, 56))
                    .size(12)
                    .color(secondary),
                space().width(Fill),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .on_press(Message::SelectBotCommand(cmd_name))
        .padding(Padding::from([6.0, 10.0]))
        .width(Fill)
        .style(move |_, status| style::list_item_button(&palette, false, status));
        list = list.push(item);
    }

    container(scrollable(list).height(Length::Shrink).width(Fill))
        .max_height(180.0)
        .padding(Padding::from([4.0, 8.0]))
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

/// Inline `@bot query` result selector strip rendered above the composer.
pub fn inline_results_popup<'a>(
    results: &'a InlineBotResults,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let header = row![
        text(format!(
            "@{} · {} result(s)",
            results.bot_username,
            results.results.len()
        ))
        .size(11)
        .font(style::font_semibold())
        .color(accent),
        space().width(Fill),
        button(icon(Icon::Close, 13.0, secondary))
            .on_press(Message::CloseInlineResults)
            .padding(2.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .align_y(Alignment::Center)
    .width(Fill);

    let mut list = Column::new().spacing(4.0).width(Fill);
    if results.results.is_empty() {
        list = list.push(
            text("No inline results returned.")
                .size(12)
                .color(secondary),
        );
    } else {
        for item in results.results.iter().take(10) {
            let title = item
                .title
                .as_deref()
                .or(item.preview_text.as_deref())
                .unwrap_or(&item.id);
            let desc = item
                .description
                .as_deref()
                .or(item.url.as_deref())
                .unwrap_or(&item.kind);
            let query_id = results.query_id;
            let result_id = item.id.clone();
            let row_btn = button(
                column![
                    text(style::truncate_line(title, 54))
                        .size(13)
                        .font(style::font_semibold()),
                    text(style::truncate_line(desc, 68))
                        .size(11)
                        .color(secondary),
                ]
                .spacing(2.0)
                .width(Fill),
            )
            .on_press(Message::SendInlineResult {
                query_id,
                result_id,
            })
            .padding(Padding::from([6.0, 10.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status));
            list = list.push(row_btn);
        }
    }

    container(
        column![header, scrollable(list).height(Length::Shrink).width(Fill),]
            .spacing(4.0)
            .width(Fill),
    )
    .max_height(210.0)
    .padding(Padding::from([6.0, 12.0]))
    .width(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}

/// Callback answer toast/alert banner shown after pressing an inline bot button.
pub fn callback_alert_banner<'a>(alert: &'a str, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    container(
        row![
            text(alert)
                .size(12)
                .color(style::color(palette.colors.text_primary))
                .width(Fill),
            button(icon(Icon::Close, 13.0, secondary))
                .on_press(Message::DismissCallbackAlert)
                .padding(2.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([6.0, 12.0]))
    .width(Fill)
    .style(move |_| container::Style {
        background: Some(iced::Background::Color(Color { a: 0.14, ..accent })),
        border: Border {
            color: Color { a: 0.3, ..accent },
            width: 1.0,
            radius: 0.0.into(),
        },
        ..Default::default()
    })
    .into()
}

/// Render active bot overlays (callback alert, inline results, slash commands,
/// and reply keyboard) cleanly above the composer input.
pub fn composer_bot_overlays<'a>(
    app: &'a tgx_desktop::App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let peer_id = app.main.chat_pane.peer_id?;
    let mut col = Column::new().width(Fill);
    let mut any = false;

    if let Some(alert) = &app.main.bots.callback_alert {
        col = col
            .push(callback_alert_banner(alert, palette))
            .push(style::divider_h(palette));
        any = true;
    }

    if let Some(results) = &app.main.bots.inline_results {
        col = col
            .push(inline_results_popup(results, palette))
            .push(style::divider_h(palette));
        any = true;
    } else {
        let cmds = app
            .main
            .bots
            .filtered_commands(peer_id, &app.main.composer.text);
        if !cmds.is_empty() && !app.main.tools.autocomplete.is_open() {
            col = col
                .push(bot_commands_popup(cmds, palette))
                .push(style::divider_h(palette));
            any = true;
        }
    }

    if let Some(rows) = app.main.bots.reply_keyboard(peer_id) {
        col = col
            .push(reply_keyboard_view(rows, palette))
            .push(style::divider_h(palette));
        any = true;
    }

    any.then(|| col.into())
}
