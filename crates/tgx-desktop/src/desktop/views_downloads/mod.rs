//! Download manager overlay: padded modal card, destination bar, filter &
//! bulk-action toolbar, transfer list, and destination editor modal.

mod card;
mod styles;

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, stack, text, text_input, Column,
    Row,
};
use iced::{Alignment, Border, Element, Fill, Length, Padding};

use tgx_desktop::download_manager::{
    default_download_dir, DownloadFilter, DownloadItem, DownloadLocationTarget, DownloadManager,
};
use tgx_desktop::media::format_size;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use self::card::{compact_path, download_row};
use self::styles::{filter_chip_style, modal_card_framed, outlined_button, tinted_action_button};
use super::icons::{icon, Icon};
use super::style;
use super::Message;

const MODAL_MAX_WIDTH: f32 = 680.0;
const MODAL_MAX_HEIGHT: f32 = 660.0;
const LOCATION_MODAL_MAX_WIDTH: f32 = 480.0;

pub fn downloads_modal<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    if !app.main.downloads.open {
        return None;
    }

    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let manager = &app.main.downloads.manager;
    let filter = app.main.downloads.filter;
    let destination = super::downloads_actions::effective_download_dir(app);
    let destination_label = compact_path(&destination);

    let header_badge = container(icon(Icon::Download, 18.0, accent))
        .center_x(Length::Fixed(36.0))
        .center_y(Length::Fixed(36.0))
        .style(move |_| {
            container::Style::default()
                .background(style::color_alpha(palette.colors.accent, 0.14))
                .border(Border::default().rounded(10.0))
        });

    let header = container(
        row![
            header_badge,
            column![
                text("Downloads")
                    .size(17)
                    .font(style::font_semibold())
                    .color(primary),
                text(header_subtitle(manager)).size(12).color(secondary),
            ]
            .spacing(2.0),
            space().width(Fill),
            button(
                row![
                    icon(Icon::FolderOpen, 15.0, primary),
                    text("Open folder").size(12).color(primary),
                ]
                .spacing(6.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::DownloadOpenFolder(None))
            .padding(Padding::from([7.0, 12.0]))
            .style(move |_, status| outlined_button(&palette, status, None)),
            button(icon(Icon::Close, 18.0, secondary))
                .on_press(Message::CloseDownloads)
                .padding(7.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([16.0, 20.0]))
    .width(Fill);

    let destination_card = container(
        row![
            container(icon(Icon::Folder, 16.0, accent))
                .center_x(Length::Fixed(32.0))
                .center_y(Length::Fixed(32.0))
                .style(move |_| {
                    container::Style::default()
                        .background(style::color_alpha(palette.colors.accent, 0.12))
                        .border(Border::default().rounded(8.0))
                }),
            column![
                text("Save location").size(11).color(secondary),
                text(style::truncate_width(&destination_label, 400.0, 12.0))
                    .size(12)
                    .font(style::font_medium())
                    .color(primary),
            ]
            .spacing(2.0)
            .width(Fill),
            button(text("Change").size(12).font(style::font_medium()))
                .on_press(Message::DownloadChangeDefaultLocation)
                .padding(Padding::from([6.0, 12.0]))
                .style(move |_, status| outlined_button(&palette, status, Some(accent))),
        ]
        .spacing(12.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([10.0, 14.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(
                Border::default()
                    .color(style::color_alpha(palette.colors.border, 0.85))
                    .width(1.0)
                    .rounded(10.0),
            )
    });

    let mut top_controls = Column::new()
        .spacing(12.0)
        .width(Fill)
        .push(destination_card);

    let items = manager.items();
    if !items.is_empty() {
        top_controls = top_controls.push(toolbar_row(manager, filter, palette));
    }

    let controls_section = container(top_controls)
        .padding(Padding {
            top: 14.0,
            right: 20.0,
            bottom: 12.0,
            left: 20.0,
        })
        .width(Fill);

    let filtered: Vec<(usize, &DownloadItem)> = items
        .iter()
        .enumerate()
        .filter(|(_, item)| filter.matches(item.status))
        .collect();
    let allow_reorder = filter == DownloadFilter::All && items.len() > 1;
    let total = items.len();

    let body: Element<'_, Message> = if items.is_empty() {
        empty_state(
            "No downloads yet",
            "Use Download on any attachment in a chat or comment thread to track and manage it here.",
            None,
            palette,
        )
    } else if filtered.is_empty() {
        let (title, hint) = match filter {
            DownloadFilter::Active => (
                "No active downloads",
                "Queued, running, and paused transfers appear here.",
            ),
            DownloadFilter::Completed => (
                "No completed downloads",
                "Finished files stay here for quick access.",
            ),
            DownloadFilter::Failed => (
                "No failed downloads",
                "Downloads that hit an error appear here so you can retry them.",
            ),
            DownloadFilter::All => ("No downloads yet", ""),
        };
        empty_state(
            title,
            hint,
            Some((
                "Show all downloads",
                Message::DownloadSetFilter(DownloadFilter::All),
            )),
            palette,
        )
    } else {
        let mut list = Column::new().spacing(10.0).width(Fill);
        for (index, item) in filtered {
            list = list.push(download_row(
                app,
                item,
                index,
                total,
                allow_reorder,
                palette,
            ));
        }
        let padded_list = container(list)
            .padding(Padding {
                top: 2.0,
                right: 20.0,
                bottom: 20.0,
                left: 20.0,
            })
            .width(Fill);
        scrollable(padded_list)
            .height(Length::Shrink)
            .width(Fill)
            .style(move |_, status| style::thin_scrollable(&palette, status))
            .into()
    };

    let modal =
        container(column![header, style::divider_h(palette), controls_section, body,].width(Fill))
            .width(Fill)
            .max_width(MODAL_MAX_WIDTH)
            .max_height(MODAL_MAX_HEIGHT)
            .style(move |_| modal_card_framed(&palette));

    Some(centered(modal.into(), Message::CloseDownloads, palette))
}

fn toolbar_row<'a>(
    manager: &DownloadManager,
    active_filter: DownloadFilter,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let total = manager.items().len();
    let in_progress = manager.in_progress_count();
    let completed = manager.completed_count();
    let failed = manager.failed_count();
    let active_or_queued = manager.active_count() + manager.queued_count();
    let retryable = manager.paused_count() + failed;

    let mut filters = Row::new().spacing(6.0).align_y(Alignment::Center);
    filters = filters.push(filter_chip(
        "All",
        total,
        DownloadFilter::All,
        active_filter == DownloadFilter::All,
        palette,
    ));
    filters = filters.push(filter_chip(
        "Active",
        in_progress,
        DownloadFilter::Active,
        active_filter == DownloadFilter::Active,
        palette,
    ));
    filters = filters.push(filter_chip(
        "Saved",
        completed,
        DownloadFilter::Completed,
        active_filter == DownloadFilter::Completed,
        palette,
    ));
    if failed > 0 || active_filter == DownloadFilter::Failed {
        filters = filters.push(filter_chip(
            "Failed",
            failed,
            DownloadFilter::Failed,
            active_filter == DownloadFilter::Failed,
            palette,
        ));
    }

    let accent = style::color(palette.colors.accent);
    let secondary = style::color(palette.colors.text_secondary);
    let mut bulk = Row::new().spacing(6.0).align_y(Alignment::Center);
    if active_or_queued > 0 {
        bulk = bulk.push(
            button(
                row![
                    icon(Icon::Pause, 13.0, secondary),
                    text("Pause all").size(11).color(secondary),
                ]
                .spacing(5.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::DownloadPauseAll)
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| outlined_button(&palette, status, None)),
        );
    }
    if retryable > 0 {
        bulk = bulk.push(
            button(
                row![
                    icon(Icon::Play, 13.0, accent),
                    text("Resume all").size(11).color(accent),
                ]
                .spacing(5.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::DownloadResumeAll)
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| tinted_action_button(status, palette.colors.accent)),
        );
    }
    if completed > 0 {
        bulk = bulk.push(
            button(
                row![
                    icon(Icon::Trash, 13.0, secondary),
                    text("Clear saved").size(11).color(secondary),
                ]
                .spacing(5.0)
                .align_y(Alignment::Center),
            )
            .on_press(Message::DownloadClearCompleted)
            .padding(Padding::from([5.0, 10.0]))
            .style(move |_, status| outlined_button(&palette, status, None)),
        );
    }

    row![filters, space().width(Fill), bulk]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill)
        .into()
}

fn filter_chip<'a>(
    label: &'a str,
    count: usize,
    target: DownloadFilter,
    selected: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let fg = if selected {
        style::color(palette.colors.accent)
    } else {
        style::color(palette.colors.text_secondary)
    };
    let count_bg = if selected {
        style::color_alpha(palette.colors.accent, 0.20)
    } else {
        style::color_alpha(palette.colors.text_secondary, 0.14)
    };

    let content = row![
        text(label)
            .size(12)
            .font(if selected {
                style::font_semibold()
            } else {
                style::font_medium()
            })
            .color(fg),
        container(
            text(count.to_string())
                .size(10)
                .font(style::font_semibold())
                .color(fg),
        )
        .padding(Padding::from([1.0, 5.0]))
        .style(move |_| {
            container::Style::default()
                .background(count_bg)
                .border(Border::default().rounded(8.0))
        }),
    ]
    .spacing(6.0)
    .align_y(Alignment::Center);

    button(content)
        .on_press(Message::DownloadSetFilter(target))
        .padding(Padding::from([5.0, 10.0]))
        .style(move |_, status| filter_chip_style(&palette, selected, status))
        .into()
}

fn empty_state<'a>(
    title: &'a str,
    subtitle: &'a str,
    action: Option<(&'a str, Message)>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let badge = container(icon(
        Icon::Download,
        28.0,
        style::color_alpha(palette.colors.accent, 0.85),
    ))
    .center_x(Length::Fixed(58.0))
    .center_y(Length::Fixed(58.0))
    .style(move |_| {
        container::Style::default()
            .background(style::color_alpha(palette.colors.accent, 0.10))
            .border(Border::default().rounded(29.0))
    });

    let mut col = Column::new()
        .spacing(10.0)
        .align_x(Alignment::Center)
        .width(Fill)
        .push(badge)
        .push(
            text(title)
                .size(15)
                .font(style::font_semibold())
                .color(primary),
        );

    if !subtitle.is_empty() {
        col = col.push(
            text(subtitle)
                .size(12)
                .color(secondary)
                .align_x(iced::alignment::Horizontal::Center),
        );
    }

    if let Some((label, message)) = action {
        col = col.push(
            container(
                button(
                    text(label)
                        .size(12)
                        .font(style::font_medium())
                        .color(accent),
                )
                .on_press(message)
                .padding(Padding::from([7.0, 14.0]))
                .style(move |_, status| tinted_action_button(status, palette.colors.accent)),
            )
            .padding(Padding {
                top: 4.0,
                ..Padding::ZERO
            }),
        );
    }

    container(col)
        .padding(Padding::from([42.0, 32.0]))
        .width(Fill)
        .center_x(Fill)
        .into()
}

fn header_subtitle(manager: &DownloadManager) -> String {
    let active = manager.active_count();
    let queued = manager.queued_count();
    if active + queued > 0 {
        let mut parts = Vec::new();
        if active > 0 {
            parts.push(format!("{active} active"));
        }
        if queued > 0 {
            parts.push(format!("{queued} queued"));
        }
        let speed = manager.total_speed_bytes_per_sec();
        if speed > 0.0 {
            parts.push(format!("{}/s", format_size(Some(speed.round() as u64))));
        }
        return parts.join(" · ");
    }

    if manager.is_empty() {
        return "No active transfers".to_string();
    }

    let mut parts = Vec::new();
    let completed = manager.completed_count();
    let paused = manager.paused_count();
    let failed = manager.failed_count();
    if completed > 0 {
        parts.push(format!("{completed} saved"));
    }
    if paused > 0 {
        parts.push(format!("{paused} paused"));
    }
    if failed > 0 {
        parts.push(format!("{failed} failed"));
    }
    if parts.is_empty() {
        "No active transfers".to_string()
    } else {
        parts.join(" · ")
    }
}

pub fn download_location_modal<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let editor = app.main.downloads.location_editor.as_ref()?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let error_hex = palette.colors.status_error;
    let error_color = style::color(error_hex);

    let (title, item_name) = match editor.target {
        DownloadLocationTarget::Default => ("Default downloads folder", None),
        DownloadLocationTarget::Item(id) => (
            "Change download folder",
            app.main
                .downloads
                .manager
                .get(id)
                .map(|item| item.file_name.as_str()),
        ),
    };

    let header = row![
        container(icon(Icon::FolderOpen, 17.0, accent))
            .center_x(Length::Fixed(32.0))
            .center_y(Length::Fixed(32.0))
            .style(move |_| {
                container::Style::default()
                    .background(style::color_alpha(palette.colors.accent, 0.14))
                    .border(Border::default().rounded(8.0))
            }),
        text(title)
            .size(16)
            .font(style::font_semibold())
            .color(primary),
        space().width(Fill),
        button(icon(Icon::Close, 17.0, secondary))
            .on_press(Message::DownloadLocationCancel)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(10.0)
    .align_y(Alignment::Center)
    .width(Fill);

    let mut body = Column::new().spacing(12.0).width(Fill);
    if let Some(file_name) = item_name {
        body = body.push(
            container(
                row![
                    icon(Icon::Document, 14.0, secondary),
                    text(style::truncate_width(file_name, 360.0, 12.0))
                        .size(12)
                        .font(style::font_medium())
                        .color(primary),
                ]
                .spacing(8.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .padding(Padding::from([8.0, 10.0]))
            .width(Fill)
            .style(move |_| {
                container::Style::default()
                    .background(style::color(palette.colors.surface_alt))
                    .border(Border::default().rounded(8.0))
            }),
        );
    }

    body = body
        .push(
            text("Enter an absolute folder path. ~/ expands to your home directory.")
                .size(12)
                .color(secondary),
        )
        .push(
            text_input("Folder path", &editor.value)
                .on_input(Message::DownloadLocationInput)
                .on_submit(Message::DownloadLocationSubmit)
                .padding(Padding::from([10.0, 12.0]))
                .size(13)
                .style(move |_, status| style::input(&palette, status)),
        );

    if let Some(error) = &editor.error {
        body = body.push(
            container(text(error).size(12).color(error_color))
                .padding(Padding::from([8.0, 10.0]))
                .width(Fill)
                .style(move |_| {
                    container::Style::default()
                        .background(style::color_alpha(error_hex, 0.12))
                        .border(
                            Border::default()
                                .color(style::color_alpha(error_hex, 0.35))
                                .width(1.0)
                                .rounded(8.0),
                        )
                }),
        );
    }

    let default_dir = default_download_dir().to_string_lossy().into_owned();
    let mut footer = Row::new()
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill);
    if editor.value.trim() != default_dir {
        footer = footer.push(
            button(text("Use default").size(12).color(secondary))
                .on_press(Message::DownloadResetDefaultLocation)
                .padding(Padding::from([8.0, 12.0]))
                .style(move |_, status| outlined_button(&palette, status, None)),
        );
    }
    footer = footer
        .push(space().width(Fill))
        .push(
            button(text("Cancel").size(13))
                .on_press(Message::DownloadLocationCancel)
                .padding(Padding::from([8.0, 14.0]))
                .style(move |_, status| outlined_button(&palette, status, None)),
        )
        .push(
            button(text("Save location").size(13).font(style::font_medium()))
                .on_press(Message::DownloadLocationSubmit)
                .padding(Padding::from([8.0, 16.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
        );

    let modal = container(
        column![
            container(header)
                .padding(Padding::from([14.0, 20.0]))
                .width(Fill),
            style::divider_h(palette),
            container(column![body, footer].spacing(16.0).width(Fill))
                .padding(Padding::from([16.0, 20.0]))
                .width(Fill),
        ]
        .width(Fill),
    )
    .width(Fill)
    .max_width(LOCATION_MODAL_MAX_WIDTH)
    .style(move |_| modal_card_framed(&palette));

    Some(centered(
        modal.into(),
        Message::DownloadLocationCancel,
        palette,
    ))
}

fn centered<'a>(
    modal: Element<'a, Message>,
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
    let modal_shield = mouse_area(modal).on_press(Message::Noop);
    stack![
        backdrop,
        container(modal_shield)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .padding(24.0),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}
