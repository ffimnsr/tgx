//! Telegram Desktop UI style primitives and formatting helpers for the
//! Chat Info Sidebar and Chat Area.

use iced::border::Radius;
use iced::widget::{button, container, space};
use iced::{Background, Border, Color, Element, Fill, Length, Shadow};

use tgx_desktop::theme::ThemePalette;

use super::style;

/// Recessed darker 10px band separating major sections in Telegram Desktop's
/// Chat Info Sidebar (Hero/Tiles | Link/Description | Shared Media | Members).
pub fn section_band<'a, M: 'a>(palette: ThemePalette) -> Element<'a, M> {
    let band_bg = if style::is_dark(&palette) {
        style::color(palette.colors.background)
    } else {
        style::color(palette.colors.surface_alt)
    };
    let border = style::color(palette.colors.border);
    container(space())
        .width(Fill)
        .height(Length::Fixed(10.0))
        .style(move |_| {
            container::Style::default()
                .background(band_bg)
                .border(Border {
                    color: border,
                    width: 0.5,
                    radius: 0.0.into(),
                })
        })
        .into()
}

/// Elevated rounded card tile used in the Chat Info action row
/// (`Search`, `Manage`, `Stats`, `Join`, `Leave`, etc.).
pub fn info_action_tile(
    palette: &ThemePalette,
    danger: bool,
    status: button::Status,
) -> button::Style {
    let dark = style::is_dark(palette);
    let base_bg = style::color(palette.colors.surface_alt);
    let background = match status {
        button::Status::Hovered => {
            if dark {
                Color::from_rgba(1.0, 1.0, 1.0, 0.11)
            } else {
                style::color(palette.colors.border)
            }
        }
        button::Status::Pressed => {
            if dark {
                Color::from_rgba(1.0, 1.0, 1.0, 0.16)
            } else {
                style::color(palette.colors.border)
            }
        }
        button::Status::Disabled => style::color_alpha(palette.colors.surface_alt, 0.5),
        _ => base_bg,
    };
    let text_color = if danger {
        style::color(palette.colors.status_error)
    } else if matches!(status, button::Status::Disabled) {
        style::color(palette.colors.text_secondary)
    } else {
        style::color(palette.colors.text_primary)
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color,
        border: Border::default().rounded(10.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Clean danger row button (e.g. `Leave channel`, `Leave group`) matching
/// Telegram Desktop's subtle hover row instead of a loud solid red rectangle.
pub fn info_danger_row(palette: &ThemePalette, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => style::color_alpha(palette.colors.status_error, 0.12),
        button::Status::Pressed => style::color_alpha(palette.colors.status_error, 0.20),
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: style::color(palette.colors.status_error),
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Rounded square colored file/link badge used in Shared Files & Shared Links
/// rows (`44x44`, radius `8px`).
pub fn info_square_badge(bg_hex: u32, radius: f32) -> container::Style {
    container::Style::default()
        .background(style::color(bg_hex))
        .color(Color::WHITE)
        .border(Border::default().rounded(radius))
}

/// Pick a Telegram-style file badge color based on filename extension.
pub fn file_badge_color(file_name: &str, fallback_accent: u32) -> u32 {
    let ext = file_name
        .rsplit('.')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    match ext.as_str() {
        "mkv" | "mp4" | "mov" | "avi" | "webm" => 0x4EA952,
        "pdf" | "ppt" | "pptx" => 0xE05A47,
        "zip" | "rar" | "7z" | "tar" | "gz" => 0xE59A3C,
        "mp3" | "flac" | "ogg" | "wav" | "m4a" => 0x8B6CE8,
        _ => fallback_accent,
    }
}

/// Translucent dark pill overlay placed on video thumbnails & media grid tiles
/// (`05:34`, `121.2 MB`).
pub fn media_overlay_badge() -> container::Style {
    container::Style::default()
        .background(Color::from_rgba(0.0, 0.0, 0.0, 0.58))
        .color(Color::WHITE)
        .border(Border::default().rounded(6.0))
}

/// Floating 30px circular forward/share button tucked outside the bottom-right
/// corner of channel and media bubbles.
pub fn floating_share_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let dark = style::is_dark(palette);
    let base_alpha = if dark { 0.42 } else { 0.28 };
    let alpha = match status {
        button::Status::Hovered => base_alpha + 0.18,
        button::Status::Pressed => base_alpha + 0.28,
        _ => base_alpha,
    };
    button::Style {
        background: Some(Background::Color(Color::from_rgba(0.0, 0.0, 0.0, alpha))),
        text_color: Color::WHITE,
        border: Border::default().rounded(15.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Unobtrusive reaction `+` trigger that blends cleanly at rest and highlights
/// on hover or while the picker is open.
pub fn subtle_reaction_add(
    palette: &ThemePalette,
    active: bool,
    status: button::Status,
) -> button::Style {
    let dark = style::is_dark(palette);
    let tint = if dark {
        Color::from_rgb(1.0, 1.0, 1.0)
    } else {
        Color::from_rgb(0.0, 0.0, 0.0)
    };
    let background = if active {
        Some(Background::Color(style::color_alpha(
            palette.colors.accent,
            0.22,
        )))
    } else {
        match status {
            button::Status::Hovered => Some(Background::Color(Color { a: 0.12, ..tint })),
            button::Status::Pressed => Some(Background::Color(Color { a: 0.20, ..tint })),
            _ => None,
        }
    };
    button::Style {
        background,
        text_color: if active {
            style::color(palette.colors.accent)
        } else {
            style::color(palette.colors.text_secondary)
        },
        border: Border::default().rounded(10.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Full-width docked comment bar button at the bottom of a channel post bubble.
pub fn comment_strip_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let dark = style::is_dark(palette);
    let tint = if dark {
        Color::from_rgb(1.0, 1.0, 1.0)
    } else {
        Color::from_rgb(0.0, 0.0, 0.0)
    };
    let background = match status {
        button::Status::Hovered => Some(Background::Color(Color { a: 0.07, ..tint })),
        button::Status::Pressed => Some(Background::Color(Color { a: 0.12, ..tint })),
        _ => None,
    };
    button::Style {
        background,
        text_color: style::color(palette.colors.accent),
        border: Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius: Radius {
                top_left: 0.0,
                top_right: 0.0,
                bottom_right: 8.0,
                bottom_left: 8.0,
            },
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Accent pill badge for unread count overlapping the Jump-to-Bottom FAB.
pub fn unread_fab_badge(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(style::color(palette.colors.accent))
        .color(Color::WHITE)
        .border(Border::default().rounded(10.0))
}

/// Format an unsigned count with ASCII thousands commas (`25025` -> `"25,025"`).
pub fn format_comma_count(value: u32) -> String {
    let digits = value.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (idx, ch) in digits.chars().rev().enumerate() {
        if idx > 0 && idx % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

/// Format a member/subscriber count label for a peer kind.
pub fn format_peer_count(count: u32, is_channel: bool) -> String {
    let num = format_comma_count(count);
    match (is_channel, count) {
        (true, 1) => format!("{num} subscriber"),
        (true, _) => format!("{num} subscribers"),
        (false, 1) => format!("{num} member"),
        (false, _) => format!("{num} members"),
    }
}

fn civil_from_timestamp(timestamp: i64) -> (i64, u32, u32, u32, u32) {
    let days = timestamp.div_euclid(86_400);
    let secs = timestamp.rem_euclid(86_400) as u32;
    let hour = secs / 3_600;
    let minute = (secs % 3_600) / 60;
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    let year = if month <= 2 { year + 1 } else { year };
    (year, month, day, hour, minute)
}

fn month_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        12 => "December",
        _ => "Unknown",
    }
}

fn month_short(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        12 => "Dec",
        _ => "Unk",
    }
}

/// Month group heading for Shared Media / Files / Links (e.g. `"December"`).
pub fn format_month_heading(timestamp: i64) -> String {
    let (_, month, _, _, _) = civil_from_timestamp(timestamp);
    month_name(month).to_string()
}

/// Compact Telegram-style file/link timestamp (`"Oct 23 at 22:21"`).
pub fn format_file_timestamp(timestamp: i64) -> String {
    let (_, month, day, hour, minute) = civil_from_timestamp(timestamp);
    format!(
        "{} {} at {:02}:{:02}",
        month_short(month),
        day,
        hour,
        minute
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_comma_counts_and_peer_labels() {
        assert_eq!(format_comma_count(0), "0");
        assert_eq!(format_comma_count(999), "999");
        assert_eq!(format_comma_count(1_000), "1,000");
        assert_eq!(format_comma_count(25_025), "25,025");
        assert_eq!(format_comma_count(100_192), "100,192");
        assert_eq!(format_peer_count(1, true), "1 subscriber");
        assert_eq!(format_peer_count(100_192, true), "100,192 subscribers");
        assert_eq!(format_peer_count(1, false), "1 member");
        assert_eq!(format_peer_count(25_025, false), "25,025 members");
    }

    #[test]
    fn formats_month_heading_and_file_timestamp() {
        // 2026-10-23 22:21:00 UTC
        let ts = 1_792_794_060;
        assert_eq!(format_month_heading(ts), "October");
        assert_eq!(format_file_timestamp(ts), "Oct 23 at 22:21");
    }
}
