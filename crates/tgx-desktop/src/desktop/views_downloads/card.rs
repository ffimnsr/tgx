//! Per-item download card: media icon badge, status pill, metadata/progress,
//! and action bar (pause/resume/retry, show/change folder, reorder, remove).

use std::path::Path;

use iced::widget::{button, column, container, progress_bar, row, space, text, Column, Row};
use iced::{Alignment, Background, Border, Element, Fill, Length, Padding};

use tgx_desktop::download_manager::{DownloadItem, DownloadStatus};
use tgx_desktop::media::format_size;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::styles::{compact_icon_button, outlined_button, tinted_action_button};
use crate::desktop::icons::{icon, Icon};
use crate::desktop::style;
use crate::desktop::Message;

pub(super) fn download_row<'a>(
    app: &'a App,
    item: &'a DownloadItem,
    index: usize,
    total: usize,
    allow_reorder: bool,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let error_hex = palette.colors.status_error;
    let error_color = style::color(error_hex);
    let online_hex = palette.colors.status_online;
    let warning_hex = palette.colors.status_warning;

    let source = app
        .main
        .chat_list
        .peer(item.peer_id)
        .map(|peer| peer.display_name.clone())
        .unwrap_or_else(|| format!("Chat {}", item.peer_id.0));

    let glyph = media_glyph(item);
    let (badge_hex, status_pill_label) = match item.status {
        DownloadStatus::Downloading => (palette.colors.accent, "Downloading"),
        DownloadStatus::Queued => (palette.colors.text_secondary, "Queued"),
        DownloadStatus::Stopping => (warning_hex, "Stopping"),
        DownloadStatus::Paused => (warning_hex, "Paused"),
        DownloadStatus::Completed => (online_hex, "Saved"),
        DownloadStatus::Failed => (error_hex, "Failed"),
    };
    let badge_color = style::color(badge_hex);

    let icon_hex = match item.status {
        DownloadStatus::Completed => online_hex,
        DownloadStatus::Failed => error_hex,
        _ => palette.colors.accent,
    };

    let status_pill = container(
        text(status_pill_label)
            .size(10)
            .font(style::font_semibold())
            .color(badge_color),
    )
    .padding(Padding::from([2.0, 8.0]))
    .style(move |_| {
        container::Style::default()
            .background(style::color_alpha(badge_hex, 0.14))
            .border(Border::default().rounded(10.0))
    });

    let detail_color = if item.status == DownloadStatus::Failed {
        error_color
    } else {
        secondary
    };
    let detail_line = status_detail(item);
    let meta_text = if detail_line.is_empty() {
        style::truncate_width(&source, 320.0, 11.0)
    } else {
        format!(
            "{} · {}",
            style::truncate_width(&source, 160.0, 11.0),
            detail_line
        )
    };

    let mut details = Column::new()
        .spacing(4.0)
        .width(Fill)
        .push(
            row![
                text(style::truncate_width(&item.file_name, 370.0, 13.0))
                    .size(13)
                    .font(style::font_semibold())
                    .color(primary),
                space().width(Fill),
                status_pill,
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        )
        .push(text(meta_text).size(11).color(detail_color));

    let show_bar = matches!(
        item.status,
        DownloadStatus::Downloading
            | DownloadStatus::Stopping
            | DownloadStatus::Paused
            | DownloadStatus::Failed
    ) && (item.progress().is_some() || item.downloaded_bytes > 0);

    if show_bar {
        let value = item.progress().unwrap_or(0.0);
        let bar_color = match item.status {
            DownloadStatus::Failed => error_color,
            DownloadStatus::Paused | DownloadStatus::Stopping => style::color(warning_hex),
            _ => accent,
        };
        details = details.push(
            container(
                progress_bar(0.0..=1.0, value)
                    .girth(5.5)
                    .length(Fill)
                    .style(move |_| iced::widget::progress_bar::Style {
                        background: Background::Color(style::color_alpha(
                            palette.colors.border,
                            0.95,
                        )),
                        bar: Background::Color(bar_color),
                        border: Border::default().rounded(3.0),
                    }),
            )
            .padding(Padding {
                top: 3.0,
                ..Padding::ZERO
            })
            .width(Fill),
        );
    }

    let mut left_actions = Row::new().spacing(6.0).align_y(Alignment::Center);
    match item.status {
        DownloadStatus::Downloading | DownloadStatus::Queued => {
            left_actions = left_actions.push(card_action_button(
                Icon::Pause,
                "Pause",
                Message::DownloadPause(item.id),
                palette,
                None,
            ));
        }
        DownloadStatus::Paused => {
            left_actions = left_actions.push(card_action_button(
                Icon::Play,
                "Resume",
                Message::DownloadStart(item.id),
                palette,
                Some(palette.colors.accent),
            ));
        }
        DownloadStatus::Failed => {
            left_actions = left_actions.push(card_action_button(
                Icon::Refresh,
                "Retry",
                Message::DownloadStart(item.id),
                palette,
                Some(palette.colors.accent),
            ));
        }
        DownloadStatus::Completed => {
            left_actions = left_actions.push(card_action_button(
                Icon::FolderOpen,
                "Show in folder",
                Message::DownloadOpenFolder(Some(item.id)),
                palette,
                Some(palette.colors.accent),
            ));
        }
        DownloadStatus::Stopping => {}
    }

    if item.status != DownloadStatus::Stopping {
        left_actions = left_actions.push(card_action_button(
            Icon::Folder,
            "Change folder",
            Message::DownloadChangeLocation(item.id),
            palette,
            None,
        ));
    }

    let mut right_actions = Row::new().spacing(4.0).align_y(Alignment::Center);
    if allow_reorder {
        let up_enabled = index > 0;
        let down_enabled = index + 1 < total;
        right_actions = right_actions
            .push(
                button(icon(
                    Icon::ChevronUp,
                    14.0,
                    if up_enabled {
                        secondary
                    } else {
                        style::color_alpha(palette.colors.text_secondary, 0.28)
                    },
                ))
                .on_press_maybe(up_enabled.then_some(Message::DownloadMoveUp(item.id)))
                .padding(Padding::from([5.0, 6.0]))
                .style(move |_, status| compact_icon_button(&palette, status)),
            )
            .push(
                button(icon(
                    Icon::ChevronDown,
                    14.0,
                    if down_enabled {
                        secondary
                    } else {
                        style::color_alpha(palette.colors.text_secondary, 0.28)
                    },
                ))
                .on_press_maybe(down_enabled.then_some(Message::DownloadMoveDown(item.id)))
                .padding(Padding::from([5.0, 6.0]))
                .style(move |_, status| compact_icon_button(&palette, status)),
            );
    }

    let remove_label = if item.status == DownloadStatus::Completed {
        "Remove"
    } else {
        "Cancel"
    };
    right_actions = right_actions.push(card_action_button(
        Icon::Trash,
        remove_label,
        Message::DownloadRemove(item.id),
        palette,
        Some(error_hex),
    ));

    let actions = row![left_actions, space().width(Fill), right_actions]
        .spacing(8.0)
        .align_y(Alignment::Center)
        .width(Fill);

    let card_border_color = match item.status {
        DownloadStatus::Downloading => style::color_alpha(palette.colors.accent, 0.42),
        DownloadStatus::Failed => style::color_alpha(error_hex, 0.40),
        _ => style::color_alpha(palette.colors.border, 0.85),
    };

    container(
        column![
            row![
                container(icon(glyph, 20.0, style::color(icon_hex)))
                    .center_x(Length::Fixed(40.0))
                    .center_y(Length::Fixed(40.0))
                    .style(move |_| {
                        container::Style::default()
                            .background(style::color_alpha(icon_hex, 0.13))
                            .border(Border::default().rounded(10.0))
                    }),
                details,
            ]
            .spacing(12.0)
            .align_y(Alignment::Start)
            .width(Fill),
            actions,
        ]
        .spacing(10.0)
        .width(Fill),
    )
    .padding(Padding::from([12.0, 14.0]))
    .width(Fill)
    .style(move |_| {
        container::Style::default()
            .background(style::color(palette.colors.surface_alt))
            .border(
                Border::default()
                    .color(card_border_color)
                    .width(1.0)
                    .rounded(10.0),
            )
    })
    .into()
}

fn card_action_button<'a>(
    glyph: Icon,
    label: &'a str,
    message: Message,
    palette: ThemePalette,
    tint_hex: Option<u32>,
) -> Element<'a, Message> {
    let fg = tint_hex
        .map(style::color)
        .unwrap_or_else(|| style::color(palette.colors.text_primary));
    let btn = button(
        row![
            icon(glyph, 13.0, fg),
            text(label).size(11).font(style::font_medium()).color(fg),
        ]
        .spacing(5.0)
        .align_y(Alignment::Center),
    )
    .on_press(message)
    .padding(Padding::from([5.0, 10.0]));

    match tint_hex {
        Some(hex) => btn
            .style(move |_, status| tinted_action_button(status, hex))
            .into(),
        None => btn
            .style(move |_, status| outlined_button(&palette, status, None))
            .into(),
    }
}

fn media_glyph(item: &DownloadItem) -> Icon {
    let ext = item
        .target_path
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "jpg" | "jpeg" | "png" | "webp" | "gif" | "bmp" | "avif" => Icon::Photo,
        "mp4" | "mkv" | "mov" | "webm" | "avi" | "m4v" => Icon::Video,
        "mp3" | "ogg" | "opus" | "flac" | "wav" | "m4a" | "aac" => Icon::Music,
        _ => Icon::Document,
    }
}

fn status_detail(item: &DownloadItem) -> String {
    match item.status {
        DownloadStatus::Queued => {
            if let Some(total) = item.total_bytes.filter(|&bytes| bytes > 0) {
                if item.downloaded_bytes > 0 {
                    format!(
                        "{} / {}",
                        format_size(Some(item.downloaded_bytes)),
                        format_size(Some(total))
                    )
                } else {
                    format_size(Some(total))
                }
            } else if item.downloaded_bytes > 0 {
                format!("{} downloaded", format_size(Some(item.downloaded_bytes)))
            } else {
                "Waiting for slot".to_string()
            }
        }
        DownloadStatus::Downloading => {
            let mut parts = Vec::new();
            if let Some(total) = item.total_bytes.filter(|&bytes| bytes > 0) {
                parts.push(format!(
                    "{:.0}%",
                    (item.downloaded_bytes as f64 / total as f64).clamp(0.0, 1.0) * 100.0
                ));
                parts.push(format!(
                    "{} / {}",
                    format_size(Some(item.downloaded_bytes)),
                    format_size(Some(total))
                ));
            } else if item.downloaded_bytes > 0 {
                parts.push(format_size(Some(item.downloaded_bytes)));
            } else {
                parts.push("Starting…".to_string());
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
        DownloadStatus::Stopping => "Stopping transfer…".to_string(),
        DownloadStatus::Paused => {
            if let Some(total) = item.total_bytes.filter(|&bytes| bytes > 0) {
                format!(
                    "{} / {}",
                    format_size(Some(item.downloaded_bytes)),
                    format_size(Some(total))
                )
            } else if item.downloaded_bytes > 0 {
                format!("{} downloaded", format_size(Some(item.downloaded_bytes)))
            } else {
                "Paused".to_string()
            }
        }
        DownloadStatus::Completed => {
            let mut parts = Vec::new();
            let size = item
                .total_bytes
                .filter(|&bytes| bytes > 0)
                .or((item.downloaded_bytes > 0).then_some(item.downloaded_bytes));
            if let Some(bytes) = size {
                parts.push(format_size(Some(bytes)));
            }
            if let Some(dir) = item.target_dir() {
                parts.push(style::truncate_width(&compact_path(dir), 260.0, 11.0));
            }
            parts.join(" · ")
        }
        DownloadStatus::Failed => style::truncate_width(
            item.error.as_deref().unwrap_or("Download failed"),
            300.0,
            11.0,
        ),
    }
}

pub(super) fn compact_path(path: &Path) -> String {
    if let Some(home) = std::env::var_os("HOME").map(std::path::PathBuf::from) {
        if path == home {
            return "~".to_string();
        }
        if let Ok(stripped) = path.strip_prefix(&home) {
            return format!("~/{}", stripped.to_string_lossy());
        }
    }
    path.to_string_lossy().into_owned()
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
