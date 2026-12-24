//! Download manager overlay: destination row, queued/active/completed rows
//! with progress, speed/ETA, priority controls, pause/resume, remove, and
//! change-location actions. Also renders the destination editor modal.

use iced::widget::{
    button, column, container, mouse_area, progress_bar, row, scrollable, space, stack, text,
    text_input, Column,
};
use iced::{Alignment, Background, Border, Color, Element, Fill, Length, Padding};

use tgx_desktop::download_manager::{DownloadItem, DownloadLocationTarget, DownloadStatus};
use tgx_desktop::media::format_size;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

const MODAL_WIDTH: f32 = 660.0;

pub fn downloads_modal<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    if !app.main.downloads.open {
        return None;
    }
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let manager = &app.main.downloads.manager;
    let active = manager.active_count();
    let queued = manager.queued_count();
    let destination = super::downloads_actions::effective_download_dir(app);

    let header = row![
        icon(Icon::Download, 20.0, accent),
        column![
            text("Downloads")
                .size(17)
                .font(style::font_semibold())
                .color(primary),
            text(if active + queued == 0 {
                "No active transfers".to_string()
            } else {
                format!("{active} active · {queued} queued")
            })
            .size(11)
            .color(secondary),
        ]
        .spacing(1.0),
        space().width(Fill),
        button(
            row![
                icon(Icon::FolderOpen, 15.0, secondary),
                text("Open folder").size(12).color(secondary),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::DownloadOpenFolder(None))
        .padding(Padding::from([6.0, 10.0]))
        .style(move |_, status| style::secondary_button(&palette, status)),
        button(icon(Icon::Close, 18.0, secondary))
            .on_press(Message::CloseDownloads)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(10.0)
    .align_y(Alignment::Center)
    .width(Fill);

    let destination_row = container(
        row![
            column![
                text("Save new downloads to").size(11).color(secondary),
                text(style::truncate_width(
                    &destination.to_string_lossy(),
                    360.0,
                    12.0
                ))
                .size(12)
                .color(primary),
            ]
            .spacing(1.0)
            .width(Fill),
            button(text("Change folder").size(12))
                .on_press(Message::DownloadChangeDefaultLocation)
                .padding(Padding::from([6.0, 10.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(10.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([10.0, 16.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(Border::default().rounded(8.0))
    });

    let items = manager.items();
    let body: Element<'_, Message> = if items.is_empty() {
        container(
            column![
                icon(Icon::Download, 36.0, style::color_alpha(palette.colors.text_secondary, 0.6)),
                text("No downloads yet")
                    .size(15)
                    .font(style::font_semibold())
                    .color(primary),
                text("Use Download on any attachment in a chat or comment thread to start saving it here.")
                    .size(12)
                    .color(secondary),
            ]
            .spacing(8.0)
            .align_x(Alignment::Center)
            .width(Fill),
        )
        .padding(Padding::from([42.0, 24.0]))
        .width(Fill)
        .center_x(Fill)
        .into()
    } else {
        let mut list = Column::new().spacing(8.0).width(Fill);
        let total = items.len();
        for (index, item) in items.iter().enumerate() {
            list = list.push(download_row(app, item, index, total, palette));
        }
        scrollable(list)
            .height(Length::Shrink)
            .width(Fill)
            .style(move |_, status| style::thin_scrollable(&palette, status))
            .into()
    };

    let modal = container(
        column![
            header.padding(Padding::from([12.0, 16.0])),
            style::divider_h(palette),
            destination_row.padding(Padding::from([10.0, 16.0])),
            body,
        ]
        .width(Fill),
    )
    .width(Length::Fixed(MODAL_WIDTH))
    .max_height(620.0)
    .style(move |_| style::modal_card(&palette));

    Some(centered(modal.into(), Message::CloseDownloads, palette))
}

fn download_row<'a>(
    app: &'a App,
    item: &'a DownloadItem,
    index: usize,
    total: usize,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let error_color = style::color(palette.colors.status_error);
    let source = app
        .main
        .chat_list
        .peer(item.peer_id)
        .map(|peer| peer.display_name.clone())
        .unwrap_or_else(|| format!("Chat {}", item.peer_id.0));
    let glyph = media_glyph(item);
    let status_color = match item.status {
        DownloadStatus::Failed => error_color,
        DownloadStatus::Downloading => accent,
        DownloadStatus::Completed => style::color(palette.colors.status_online),
        _ => secondary,
    };

    let status_line = status_text(item);
    let mut details = Column::new()
        .spacing(3.0)
        .width(Fill)
        .push(
            row![
                text(style::truncate_line(&item.file_name, 46))
                    .size(13)
                    .font(style::font_semibold())
                    .color(primary),
                space().width(Fill),
                text(style::truncate_line(&source, 24))
                    .size(11)
                    .color(secondary),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .push(text(status_line).size(11).color(status_color));

    if let Some(progress) = item.progress() {
        if matches!(
            item.status,
            DownloadStatus::Downloading
                | DownloadStatus::Stopping
                | DownloadStatus::Paused
                | DownloadStatus::Failed
        ) && progress > 0.0
        {
            details = details.push(
                progress_bar(0.0..=1.0, progress)
                    .girth(5.0)
                    .length(Fill)
                    .style(move |_| iced::widget::progress_bar::Style {
                        background: Background::Color(style::color(palette.colors.border)),
                        bar: Background::Color(if item.status == DownloadStatus::Failed {
                            style::color(palette.colors.status_error)
                        } else {
                            accent
                        }),
                        border: Border::default().rounded(3.0),
                    }),
            );
        }
    }

    let pause_button: Element<'a, Message> = if matches!(
        item.status,
        DownloadStatus::Downloading | DownloadStatus::Queued
    ) {
        icon_action(
            Icon::Pause,
            "Stop",
            Message::DownloadPause(item.id),
            palette,
            secondary,
        )
    } else if matches!(item.status, DownloadStatus::Paused | DownloadStatus::Failed) {
        icon_action(
            Icon::Play,
            if item.status == DownloadStatus::Failed {
                "Retry"
            } else {
                "Resume"
            },
            Message::DownloadStart(item.id),
            palette,
            accent,
        )
    } else {
        Element::from(space().width(0.0))
    };

    let location_button: Element<'a, Message> = if matches!(item.status, DownloadStatus::Stopping) {
        Element::from(space().width(0.0))
    } else {
        button(
            row![
                icon(Icon::Folder, 14.0, secondary),
                text("Change folder").size(11).color(secondary),
            ]
            .spacing(5.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::DownloadChangeLocation(item.id))
        .padding(Padding::from([5.0, 8.0]))
        .style(move |_, status| style::secondary_button(&palette, status))
        .into()
    };

    let open_button: Element<'a, Message> = if item.status == DownloadStatus::Completed {
        button(
            row![
                icon(Icon::FolderOpen, 14.0, secondary),
                text("Open").size(11).color(secondary),
            ]
            .spacing(5.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::DownloadOpenFolder(Some(item.id)))
        .padding(Padding::from([5.0, 8.0]))
        .style(move |_, status| style::secondary_button(&palette, status))
        .into()
    } else {
        Element::from(space().width(0.0))
    };

    let remove_label = if item.status == DownloadStatus::Completed {
        "Remove"
    } else {
        "Cancel"
    };
    let remove_button: Element<'a, Message> = button(
        row![
            icon(Icon::Trash, 14.0, error_color),
            text(remove_label).size(11).color(error_color),
        ]
        .spacing(5.0)
        .align_y(Alignment::Center),
    )
    .on_press(Message::DownloadRemove(item.id))
    .padding(Padding::from([5.0, 8.0]))
    .style(move |_, status| style::secondary_button(&palette, status))
    .into();

    let up_button = button(icon(
        Icon::ChevronUp,
        15.0,
        if index > 0 {
            secondary
        } else {
            style::color_alpha(palette.colors.text_secondary, 0.3)
        },
    ))
    .on_press_maybe((index > 0).then_some(Message::DownloadMoveUp(item.id)))
    .padding(5.0)
    .style(move |_, status| style::icon_button(&palette, status));

    let down_button = button(icon(
        Icon::ChevronDown,
        15.0,
        if index + 1 < total {
            secondary
        } else {
            style::color_alpha(palette.colors.text_secondary, 0.3)
        },
    ))
    .on_press_maybe((index + 1 < total).then_some(Message::DownloadMoveDown(item.id)))
    .padding(5.0)
    .style(move |_, status| style::icon_button(&palette, status));

    let actions = row![
        pause_button,
        location_button,
        open_button,
        up_button,
        down_button,
        remove_button,
    ]
    .spacing(4.0)
    .align_y(Alignment::Center);

    container(
        column![
            row![
                container(icon(glyph, 20.0, accent))
                    .center_x(Length::Fixed(34.0))
                    .center_y(Length::Fixed(34.0))
                    .style(move |_| {
                        container::Style::default()
                            .background(style::color_alpha(palette.colors.accent, 0.12))
                            .border(Border::default().rounded(17.0))
                    }),
                details,
            ]
            .spacing(10.0)
            .align_y(Alignment::Center)
            .width(Fill),
            actions,
        ]
        .spacing(8.0)
        .width(Fill),
    )
    .padding(Padding::from([10.0, 12.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(
                Border::default()
                    .color(style::color_alpha(palette.colors.border, 0.8))
                    .width(1.0)
                    .rounded(9.0),
            )
    })
    .into()
}

fn icon_action<'a>(
    glyph: Icon,
    label: &'a str,
    message: Message,
    palette: ThemePalette,
    tint: Color,
) -> Element<'a, Message> {
    button(
        row![icon(glyph, 14.0, tint), text(label).size(11).color(tint),]
            .spacing(5.0)
            .align_y(Alignment::Center),
    )
    .on_press(message)
    .padding(Padding::from([5.0, 8.0]))
    .style(move |_, status| style::secondary_button(&palette, status))
    .into()
}

fn media_glyph(item: &DownloadItem) -> Icon {
    let ext = item
        .target_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" => Icon::Photo,
        "mp3" | "ogg" | "opus" | "flac" | "wav" | "m4a" => Icon::Play,
        _ => Icon::Document,
    }
}

fn status_text(item: &DownloadItem) -> String {
    match item.status {
        DownloadStatus::Queued => format!(
            "Queued · {}",
            format_size(item.total_bytes.or(Some(item.downloaded_bytes)))
        ),
        DownloadStatus::Downloading => {
            let mut parts = Vec::new();
            if let Some(total) = item.total_bytes {
                if total > 0 {
                    parts.push(format!(
                        "{:.0}%",
                        (item.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0) * 100.0
                    ));
                }
                parts.push(format!(
                    "{} / {}",
                    format_size(Some(item.downloaded_bytes)),
                    format_size(Some(total))
                ));
            } else {
                parts.push(format!(
                    "{} downloaded",
                    format_size(Some(item.downloaded_bytes))
                ));
            }
            if item.speed_bytes_per_sec > 0.0 {
                parts.push(format!(
                    "{}/s",
                    format_size(Some(item.speed_bytes_per_sec.round() as u64))
                ));
                if let Some(total) = item.total_bytes {
                    if item.speed_bytes_per_sec > 1.0 && total > item.downloaded_bytes {
                        let remaining = (total - item.downloaded_bytes) as f64;
                        let seconds = (remaining / item.speed_bytes_per_sec).round() as u64;
                        parts.push(format!("{} left", format_duration(seconds)));
                    }
                }
            }
            parts.join(" · ")
        }
        DownloadStatus::Stopping => "Stopping…".to_string(),
        DownloadStatus::Paused => {
            if let Some(total) = item.total_bytes {
                format!(
                    "Paused · {} / {}",
                    format_size(Some(item.downloaded_bytes)),
                    format_size(Some(total))
                )
            } else {
                format!(
                    "Paused · {} downloaded",
                    format_size(Some(item.downloaded_bytes))
                )
            }
        }
        DownloadStatus::Completed => format!(
            "Saved to {}",
            style::truncate_width(&item.target_path.to_string_lossy(), 360.0, 11.0)
        ),
        DownloadStatus::Failed => format!(
            "Failed: {}",
            style::truncate_line(item.error.as_deref().unwrap_or("download failed"), 62)
        ),
    }
}

fn format_duration(seconds: u64) -> String {
    if seconds >= 3600 {
        format!("{}h {:02}m", seconds / 3600, (seconds % 3600) / 60)
    } else if seconds >= 60 {
        format!("{}m {:02}s", seconds / 60, seconds % 60)
    } else {
        format!("{seconds}s")
    }
}

pub fn download_location_modal<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let editor = app.main.downloads.location_editor.as_ref()?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let error_color = style::color(palette.colors.status_error);
    let title = match editor.target {
        DownloadLocationTarget::Default => "Default downloads folder",
        DownloadLocationTarget::Item(_) => "Change download location",
    };
    let mut col = Column::new()
        .spacing(12.0)
        .width(Fill)
        .push(
            text(title)
                .size(17)
                .font(style::font_semibold())
                .color(primary),
        )
        .push(
            text("Enter an absolute folder path. ~/ expands to your home directory.")
                .size(12)
                .color(secondary),
        )
        .push(
            text_input("Folder path", &editor.value)
                .on_input(Message::DownloadLocationInput)
                .on_submit(Message::DownloadLocationSubmit)
                .padding(Padding::from([9.0, 10.0]))
                .size(13)
                .style(move |_, status| style::input(&palette, status)),
        );
    if let Some(error) = &editor.error {
        col = col.push(text(error).size(12).color(error_color));
    }
    col = col.push(
        row![
            space().width(Fill),
            button(text("Cancel").size(13))
                .on_press(Message::DownloadLocationCancel)
                .padding(Padding::from([8.0, 14.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
            button(text("Save location").size(13))
                .on_press(Message::DownloadLocationSubmit)
                .padding(Padding::from([8.0, 14.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
        ]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill),
    );

    let modal = container(col)
        .width(Length::Fixed(460.0))
        .padding(20.0)
        .style(move |_| style::modal_card(&palette));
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
    stack![
        backdrop,
        container(modal)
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
