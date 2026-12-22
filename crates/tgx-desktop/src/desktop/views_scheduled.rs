//! Rich formatting toolbar, schedule picker, and scheduled messages panel (TD-411).

use iced::widget::{
    button, column, container, row, scrollable, space, text, text_input, Column, Row,
};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding};

use tgx_core::model::PeerId;
use tgx_desktop::composer::formatting::{format_schedule_label, FormatStyle, SchedulePreset};
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

/// Compact rich-text formatting toolbar rendered above the composer input.
pub fn formatting_toolbar<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let mut bar = Row::new()
        .spacing(4.0)
        .padding(Padding::from([4.0, 12.0]))
        .align_y(Alignment::Center)
        .width(Fill);

    for fmt in FormatStyle::ALL {
        bar = bar.push(
            button(
                text(fmt.short_label())
                    .size(12)
                    .font(if fmt == FormatStyle::Bold {
                        style::font_bold()
                    } else {
                        style::font_semibold()
                    })
                    .color(secondary),
            )
            .on_press(Message::ApplyFormat(fmt))
            .padding(Padding::from([4.0, 8.0]))
            .style(move |_, status| style::icon_button(&palette, status)),
        );
    }

    bar = bar.push(space().width(Fill));

    if let Some(ts) = app.main.composer.schedule_date {
        bar = bar.push(
            container(
                row![
                    icon(Icon::Clock, 12.0, accent),
                    text(format!("Scheduled: {}", format_schedule_label(ts)))
                        .size(11)
                        .color(accent),
                    button(icon(Icon::Close, 12.0, secondary))
                        .on_press(Message::ClearScheduleDate)
                        .padding(2.0)
                        .style(move |_, status| style::icon_button(&palette, status)),
                ]
                .spacing(4.0)
                .align_y(Alignment::Center),
            )
            .padding(Padding::from([3.0, 8.0]))
            .style(move |_| container::Style {
                background: Some(iced::Background::Color(Color { a: 0.12, ..accent })),
                border: Border {
                    radius: 8.0.into(),
                    ..Default::default()
                },
                ..Default::default()
            }),
        );
    }

    container(bar)
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

/// Inline schedule picker strip with presets and custom-minutes entry.
pub fn schedule_picker_strip<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);

    let strip = row![
        icon(Icon::Clock, 15.0, accent),
        text("Schedule send:").size(12).font(style::font_semibold()),
        button(text("+15m").size(12))
            .on_press(Message::SetSchedulePreset(SchedulePreset::In15Minutes))
            .padding(Padding::from([4.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        button(text("+1h").size(12))
            .on_press(Message::SetSchedulePreset(SchedulePreset::In1Hour))
            .padding(Padding::from([4.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        button(text("Tomorrow 09:00").size(12))
            .on_press(Message::SetSchedulePreset(SchedulePreset::TomorrowMorning))
            .padding(Padding::from([4.0, 10.0]))
            .style(move |_, status| style::secondary_button(&palette, status)),
        text_input("mins", &app.main.scheduled.custom_minutes_input)
            .on_input(Message::ScheduleCustomMinutesInput)
            .on_submit(Message::ApplyCustomScheduleMinutes)
            .padding(Padding::from([4.0, 8.0]))
            .size(12)
            .width(Length::Fixed(64.0))
            .style(move |_, status| style::input(&palette, status)),
        button(text("Set").size(12))
            .on_press(Message::ApplyCustomScheduleMinutes)
            .padding(Padding::from([4.0, 10.0]))
            .style(move |_, status| style::primary_button(&palette, status)),
        space().width(Fill),
        button(icon(Icon::Close, 14.0, secondary))
            .on_press(Message::ToggleSchedulePicker)
            .padding(4.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(6.0)
    .align_y(Alignment::Center)
    .padding(Padding::from([6.0, 12.0]))
    .width(Fill);

    container(strip)
        .width(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}

/// Panel showing scheduled messages queued for `peer_id` with Send Now & Delete actions.
pub fn scheduled_messages_panel<'a>(
    app: &'a App,
    peer_id: PeerId,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    let items = app.main.scheduled.messages(peer_id);

    let header = row![
        icon(Icon::Clock, 16.0, accent),
        text(format!("Scheduled Messages ({})", items.len()))
            .size(13)
            .font(style::font_semibold()),
        space().width(Fill),
        button(icon(Icon::Refresh, 15.0, secondary))
            .on_press(Message::RefreshScheduledMessages)
            .padding(4.0)
            .style(move |_, status| style::icon_button(&palette, status)),
        button(icon(Icon::Close, 15.0, secondary))
            .on_press(Message::ToggleScheduledPanel)
            .padding(4.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(8.0)
    .align_y(Alignment::Center)
    .width(Fill);

    let mut list = Column::new().spacing(6.0).width(Fill);
    if items.is_empty() {
        list = list.push(
            text("No scheduled messages in this chat.")
                .size(12)
                .color(secondary),
        );
    } else {
        for msg in items {
            let preview = style::truncate_line(&msg.text, 64);
            let when = format_schedule_label(msg.date);
            let row_item = container(
                row![
                    column![text(preview).size(13), text(when).size(11).color(secondary),]
                        .spacing(2.0)
                        .width(Fill),
                    button(text("Send Now").size(11))
                        .on_press(Message::SendScheduledNow(msg.id))
                        .padding(Padding::from([4.0, 8.0]))
                        .style(move |_, status| style::primary_button(&palette, status)),
                    button(icon(Icon::Close, 13.0, secondary))
                        .on_press(Message::DeleteScheduled(msg.id))
                        .padding(4.0)
                        .style(move |_, status| style::icon_button(&palette, status)),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .padding(Padding::from([8.0, 10.0]))
            .style(move |_| {
                container::Style::default()
                    .background(style::color(palette.colors.surface_alt))
                    .border(Border::default().rounded(8.0))
            });
            list = list.push(row_item);
        }
    }

    container(
        column![
            header,
            scrollable(list).height(Length::Fixed(140.0)).width(Fill),
        ]
        .spacing(8.0)
        .width(Fill),
    )
    .padding(Padding::from([10.0, 14.0]))
    .width(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}
