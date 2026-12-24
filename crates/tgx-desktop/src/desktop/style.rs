//! Maps headless design tokens to authentic Telegram Desktop (`tdesktop`)
//! `iced` colors, typography helpers, and widget styles.

use iced::border::Radius;
use iced::font::Weight;
use iced::theme::Palette;
use iced::widget::{button, container, image, scrollable, space, text, text_input};
use iced::{
    Background, Border, Color, ContentFit, Element, Fill, Font, Length, Shadow, Theme, Vector,
};

use tgx_desktop::theme::{ResolvedTheme, ThemePalette};

pub const RAIL_WIDTH: f32 = 72.0;
pub const CHAT_LIST_WIDTH_WIDE: f32 = 320.0;
pub const CHAT_LIST_WIDTH_MEDIUM: f32 = 280.0;
pub const INFO_PANEL_WIDTH: f32 = 300.0;
pub const HEADER_HEIGHT: f32 = 52.0;
pub const DRAWER_WIDTH: f32 = 280.0;
pub const SETTINGS_MODAL_WIDTH: f32 = 420.0;
pub const MAX_BUBBLE_WIDTH: f32 = 460.0;
pub const SPLASH_BACKGROUND: u32 = 0xE11D48;

pub fn color(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn color_alpha(hex: u32, alpha: f32) -> Color {
    Color::from_rgba8(
        (hex >> 16) as u8,
        (hex >> 8) as u8,
        hex as u8,
        alpha.clamp(0.0, 1.0),
    )
}

pub fn font_regular() -> Font {
    tgx_desktop::fonts::ui_font()
}

pub fn font_semibold() -> Font {
    Font {
        weight: Weight::Semibold,
        ..tgx_desktop::fonts::ui_font()
    }
}

pub fn font_bold() -> Font {
    Font {
        weight: Weight::Bold,
        ..tgx_desktop::fonts::ui_font()
    }
}

pub fn font_medium() -> Font {
    Font {
        weight: Weight::Medium,
        ..tgx_desktop::fonts::ui_font()
    }
}

pub fn iced_theme(palette: &ThemePalette) -> Theme {
    let colors = &palette.colors;
    Theme::custom(
        "tgx-tdesktop",
        Palette {
            background: color(colors.background),
            text: color(colors.text_primary),
            primary: color(colors.accent),
            success: color(colors.status_online),
            warning: color(colors.status_warning),
            danger: color(colors.status_error),
        },
    )
}

pub fn default_iced_theme() -> Theme {
    iced_theme(&ThemePalette::for_theme(ResolvedTheme::Light))
}

pub fn is_dark(palette: &ThemePalette) -> bool {
    palette.colors.surface == 0x17212B
}

pub fn root(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.background))
        .color(color(palette.colors.text_primary))
}

pub fn splash_screen() -> container::Style {
    container::Style::default()
        .background(color(SPLASH_BACKGROUND))
        .color(Color::WHITE)
}

pub fn surface(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.surface))
        .color(color(palette.colors.text_primary))
}

pub fn chat_canvas(palette: &ThemePalette, wallpaper: Option<&str>) -> container::Style {
    let bg = match (is_dark(palette), wallpaper) {
        (false, Some("sage" | "classic")) => color(0xD8E4DC),
        (false, Some("sky" | "gradient")) => color(0xDCE8F4),
        (false, Some("sand")) => color(0xEAE4D9),
        (true, Some("midnight" | "gradient")) => color(0x0B121B),
        (true, Some("slate")) => color(0x131C26),
        _ => color(palette.colors.background),
    };
    container::Style::default()
        .background(bg)
        .color(color(palette.colors.text_primary))
}

pub fn rail(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.rail_background))
        .color(color(palette.colors.rail_icon))
}

pub fn divider_v<'a, M: 'a>(palette: ThemePalette) -> Element<'a, M> {
    container(space())
        .width(Length::Fixed(1.0))
        .height(Fill)
        .style(move |_| container::Style::default().background(color(palette.colors.border)))
        .into()
}

pub fn divider_h<'a, M: 'a>(palette: ThemePalette) -> Element<'a, M> {
    container(space())
        .width(Fill)
        .height(Length::Fixed(1.0))
        .style(move |_| container::Style::default().background(color(palette.colors.border)))
        .into()
}

pub fn modal_card(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.surface))
        .color(color(palette.colors.text_primary))
        .border(Border::default().rounded(12.0))
        .shadow(Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, if is_dark(palette) { 0.55 } else { 0.24 }),
            offset: Vector::new(0.0, 8.0),
            blur_radius: 28.0,
        })
}

pub fn drawer_panel(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.surface))
        .color(color(palette.colors.text_primary))
        .shadow(Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.35),
            offset: Vector::new(4.0, 0.0),
            blur_radius: 20.0,
        })
}

pub fn scrim(palette: &ThemePalette) -> container::Style {
    let alpha = if is_dark(palette) { 0.58 } else { 0.38 };
    container::Style::default().background(Color::from_rgba(0.0, 0.0, 0.0, alpha))
}

pub fn lightbox_scrim() -> container::Style {
    container::Style::default().background(Color::from_rgba(0.04, 0.06, 0.09, 0.92))
}

pub fn banner(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color_alpha(palette.colors.status_warning, 0.16))
        .color(color(palette.colors.text_primary))
        .border(Border::default().color(color_alpha(palette.colors.status_warning, 0.35)))
}

pub fn pill_badge(bg: Color, fg: Color) -> container::Style {
    container::Style::default()
        .background(bg)
        .color(fg)
        .border(Border::default().rounded(10.0))
}

pub fn date_pill(palette: &ThemePalette) -> container::Style {
    let bg = if is_dark(palette) {
        Color::from_rgba(0.11, 0.17, 0.23, 0.82)
    } else {
        Color::from_rgba(0.24, 0.34, 0.42, 0.45)
    };
    container::Style::default()
        .background(bg)
        .color(Color::WHITE)
        .border(Border::default().rounded(12.0))
}

pub fn toast_pill(palette: &ThemePalette) -> container::Style {
    let bg = if is_dark(palette) {
        color_alpha(0x202B36, 0.96)
    } else {
        color_alpha(0x1F2937, 0.92)
    };
    container::Style::default()
        .background(bg)
        .color(Color::WHITE)
        .border(Border::default().rounded(8.0))
        .shadow(Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, 0.25),
            offset: Vector::new(0.0, 4.0),
            blur_radius: 12.0,
        })
}

pub fn bubble(palette: &ThemePalette, outbound: bool) -> container::Style {
    let background = if outbound {
        palette.colors.bubble_outgoing
    } else {
        palette.colors.bubble_incoming
    };
    let radius = if outbound {
        Radius {
            top_left: 12.0,
            top_right: 12.0,
            bottom_right: 4.0,
            bottom_left: 12.0,
        }
    } else {
        Radius {
            top_left: 12.0,
            top_right: 12.0,
            bottom_right: 12.0,
            bottom_left: 4.0,
        }
    };
    container::Style::default()
        .background(color(background))
        .color(color(palette.colors.text_primary))
        .border(Border {
            color: Color::TRANSPARENT,
            width: 0.0,
            radius,
        })
        .shadow(Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, if is_dark(palette) { 0.22 } else { 0.08 }),
            offset: Vector::new(0.0, 1.0),
            blur_radius: 2.0,
        })
}

pub fn reply_quote(palette: &ThemePalette, outbound: bool) -> container::Style {
    let tint = if outbound {
        color_alpha(
            palette.colors.accent,
            if is_dark(palette) { 0.22 } else { 0.10 },
        )
    } else {
        color_alpha(
            palette.colors.accent,
            if is_dark(palette) { 0.16 } else { 0.09 },
        )
    };
    container::Style::default()
        .background(tint)
        .border(Border::default().rounded(4.0))
}

pub fn avatar_circle(bg_hex: u32, size: f32) -> container::Style {
    container::Style::default()
        .background(color(bg_hex))
        .color(Color::WHITE)
        .border(Border::default().rounded(size / 2.0))
}

/// Cached raster image handle for a local path, decoded and downscaled
/// off-thread by [`super::image_cache::ImageCache`] without blocking `view()`.
pub fn cached_image_handle_prioritized(path: &str, priority: u64) -> Option<image::Handle> {
    cached_image_handle_sized_prioritized(path, super::image_cache::THUMB_MAX_DIM, priority)
}

pub fn cached_image_handle_sized_prioritized(
    path: &str,
    max_dim: u32,
    priority: u64,
) -> Option<image::Handle> {
    super::image_cache::global_image_cache().get_or_queue_prioritized(path, max_dim, priority)
}

/// Cached raster handle bounded to `max_dim`, falling back to an already
/// decoded lower resolution of the same path while the requested size decodes.
pub fn cached_image_handle_with_fallback_prioritized(
    path: &str,
    max_dim: u32,
    priority: u64,
) -> Option<image::Handle> {
    super::image_cache::global_image_cache()
        .get_or_queue_with_fallback_prioritized(path, max_dim, priority)
}

pub fn avatar_widget<'a, M: 'a>(
    avatar_path: Option<&str>,
    initials: String,
    bg_hex: u32,
    size: f32,
    font_size: u32,
) -> Element<'a, M> {
    if let Some(handle) = avatar_path.and_then(|path| {
        super::image_cache::avatar_image_cache()
            .get_or_queue(path, super::image_cache::AVATAR_MAX_DIM)
    }) {
        return image(handle)
            .width(Length::Fixed(size))
            .height(Length::Fixed(size))
            .content_fit(ContentFit::Cover)
            .border_radius(size / 2.0)
            .into();
    }
    container(
        text(initials)
            .size(font_size)
            .font(font_bold())
            .color(Color::WHITE),
    )
    .center_x(Length::Fixed(size))
    .center_y(Length::Fixed(size))
    .style(move |_| avatar_circle(bg_hex, size))
    .into()
}

pub fn search_pill(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.surface_alt))
        .border(Border::default().rounded(17.0))
}

pub fn primary_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let enabled = !matches!(status, button::Status::Disabled);
    let background = if enabled {
        match status {
            button::Status::Hovered => color(palette.colors.accent).scale_rgb(0.92),
            button::Status::Pressed => color(palette.colors.accent).scale_rgb(0.84),
            _ => color(palette.colors.accent),
        }
    } else {
        color(palette.colors.surface_alt)
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if enabled {
            Color::WHITE
        } else {
            color(palette.colors.text_secondary)
        },
        border: Border::default().rounded(8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn outline_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let disabled = matches!(status, button::Status::Disabled);
    let background = match status {
        button::Status::Hovered => color(palette.colors.surface_hover),
        button::Status::Pressed => color(palette.colors.surface_alt),
        _ => Color::TRANSPARENT,
    };
    let border_color = if disabled {
        color(palette.colors.border)
    } else {
        color(palette.colors.accent)
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if disabled {
            color(palette.colors.text_secondary)
        } else {
            color(palette.colors.accent)
        },
        border: Border {
            color: border_color,
            width: 1.0,
            radius: 8.0.into(),
        },
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn secondary_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => color(palette.colors.surface_hover),
        button::Status::Pressed => color(palette.colors.surface_alt),
        button::Status::Disabled => color(palette.colors.surface),
        _ => Color::TRANSPARENT,
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if matches!(status, button::Status::Disabled) {
            color(palette.colors.text_secondary)
        } else {
            color(palette.colors.accent)
        },
        border: Border::default().rounded(8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn danger_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let raw = palette.colors.status_error;
    // Dark-theme error colors are light red; darken them so white labels keep
    // WCAG-readable contrast instead of washing out.
    let base = if tgx_desktop::theme::contrast_ratio(raw, 0xFFFFFF) < 4.5 {
        color(raw).scale_rgb(0.55)
    } else {
        color(raw)
    };
    let background = match status {
        button::Status::Hovered => base.scale_rgb(0.90),
        button::Status::Pressed => base.scale_rgb(0.80),
        _ => base,
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: Color::WHITE,
        border: Border::default().rounded(8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn icon_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Some(Background::Color(color(palette.colors.surface_hover))),
        button::Status::Pressed => Some(Background::Color(color(palette.colors.surface_alt))),
        _ => None,
    };
    button::Style {
        background,
        text_color: color(palette.colors.text_secondary),
        border: Border::default().rounded(20.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Translucent control surface tuned to sit on top of either bubble tone.
fn bubble_button_background(
    palette: &ThemePalette,
    status: button::Status,
    rest_alpha: f32,
) -> Color {
    let tint = if is_dark(palette) {
        Color::from_rgb(1.0, 1.0, 1.0)
    } else {
        Color::from_rgb(0.0, 0.0, 0.0)
    };
    let alpha = match status {
        button::Status::Hovered => rest_alpha + 0.08,
        button::Status::Pressed => rest_alpha + 0.16,
        button::Status::Disabled => rest_alpha * 0.5,
        _ => rest_alpha,
    };
    Color { a: alpha, ..tint }
}

/// Message bubble footer actions (reply, context menu) stay legible at rest
/// instead of blending into the bubble background until hovered.
pub fn bubble_action_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(bubble_button_background(
            palette, status, 0.10,
        ))),
        text_color: color(palette.colors.text_primary),
        border: Border::default().rounded(10.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Reaction chips embedded in a bubble need a visible resting surface.
pub fn bubble_chip_button(
    palette: &ThemePalette,
    active: bool,
    status: button::Status,
) -> button::Style {
    let background = if active {
        color_alpha(palette.colors.accent, 0.22)
    } else {
        bubble_button_background(palette, status, 0.08)
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: color(palette.colors.text_primary),
        border: Border::default().rounded(12.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

/// Inline keyboard buttons rendered inside a bot message bubble.
pub fn bubble_inline_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    button::Style {
        background: Some(Background::Color(bubble_button_background(
            palette, status, 0.06,
        ))),
        text_color: color(palette.colors.accent),
        border: Border::default()
            .color(color_alpha(palette.colors.accent, 0.35))
            .width(1.0)
            .rounded(8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn rail_button(palette: &ThemePalette, active: bool, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.07))),
        button::Status::Pressed => Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.12))),
        _ if active => Some(Background::Color(Color::from_rgba(1.0, 1.0, 1.0, 0.05))),
        _ => None,
    };
    button::Style {
        background,
        text_color: if active {
            color(palette.colors.rail_active)
        } else {
            color(palette.colors.rail_icon)
        },
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn chat_row_button(
    palette: &ThemePalette,
    selected: bool,
    status: button::Status,
) -> button::Style {
    let background = if selected {
        color(palette.colors.chat_active)
    } else {
        match status {
            button::Status::Hovered => color(palette.colors.surface_hover),
            button::Status::Pressed => color(palette.colors.surface_alt),
            _ => color(palette.colors.surface),
        }
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if selected {
            Color::WHITE
        } else {
            color(palette.colors.text_primary)
        },
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn list_item_button(
    palette: &ThemePalette,
    active: bool,
    status: button::Status,
) -> button::Style {
    let background = if active {
        color_alpha(palette.colors.accent, 0.14)
    } else {
        match status {
            button::Status::Hovered => color(palette.colors.surface_hover),
            button::Status::Pressed => color(palette.colors.surface_alt),
            _ => Color::TRANSPARENT,
        }
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: color(palette.colors.text_primary),
        border: Border::default(),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn fab_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let base = color(palette.colors.surface);
    let background = match status {
        button::Status::Hovered => color(palette.colors.surface_hover),
        button::Status::Pressed => color(palette.colors.surface_alt),
        _ => base,
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: color(palette.colors.text_secondary),
        border: Border::default()
            .color(color(palette.colors.border))
            .width(1.0)
            .rounded(22.0),
        shadow: Shadow {
            color: Color::from_rgba(0.0, 0.0, 0.0, if is_dark(palette) { 0.45 } else { 0.16 }),
            offset: Vector::new(0.0, 2.0),
            blur_radius: 8.0,
        },
        snap: true,
    }
}

pub fn send_circle_button(
    palette: &ThemePalette,
    enabled: bool,
    status: button::Status,
) -> button::Style {
    let background = if enabled {
        match status {
            button::Status::Hovered => {
                Some(Background::Color(color_alpha(palette.colors.accent, 0.14)))
            }
            button::Status::Pressed => {
                Some(Background::Color(color_alpha(palette.colors.accent, 0.24)))
            }
            _ => None,
        }
    } else {
        None
    };
    button::Style {
        background,
        text_color: if enabled {
            color(palette.colors.accent)
        } else {
            color(palette.colors.text_secondary)
        },
        border: Border::default().rounded(20.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn composer_input(palette: &ThemePalette, _status: text_input::Status) -> text_input::Style {
    text_input::Style {
        background: Background::Color(Color::TRANSPARENT),
        border: Border::default().color(Color::TRANSPARENT).width(0.0),
        icon: color(palette.colors.text_secondary),
        placeholder: color(palette.colors.text_secondary),
        value: color(palette.colors.text_primary),
        selection: color_alpha(palette.colors.accent, 0.35),
    }
}

pub fn input(palette: &ThemePalette, status: text_input::Status) -> text_input::Style {
    let focused = matches!(status, text_input::Status::Focused { .. });
    text_input::Style {
        background: Background::Color(color(palette.colors.surface_alt)),
        border: Border::default()
            .color(if focused {
                color(palette.colors.accent)
            } else {
                color(palette.colors.border)
            })
            .width(if focused { 1.5 } else { 1.0 })
            .rounded(8.0),
        icon: color(palette.colors.text_secondary),
        placeholder: color(palette.colors.text_secondary),
        value: color(palette.colors.text_primary),
        selection: color_alpha(palette.colors.accent, 0.35),
    }
}

pub fn thin_scrollable(palette: &ThemePalette, status: scrollable::Status) -> scrollable::Style {
    let scroller_color = match status {
        scrollable::Status::Active { .. } => color_alpha(palette.colors.text_secondary, 0.25),
        scrollable::Status::Hovered { .. } => color_alpha(palette.colors.text_secondary, 0.45),
        scrollable::Status::Dragged { .. } => color_alpha(palette.colors.text_secondary, 0.65),
    };
    let rail = scrollable::Rail {
        background: None,
        border: Border::default(),
        scroller: scrollable::Scroller {
            background: Background::Color(scroller_color),
            border: Border::default().rounded(3.0),
        },
    };
    scrollable::Style {
        container: container::Style::default(),
        vertical_rail: rail,
        horizontal_rail: rail,
        gap: None,
        auto_scroll: scrollable::AutoScroll {
            background: Background::Color(color(palette.colors.surface)),
            border: Border::default().rounded(4.0),
            shadow: Shadow::default(),
            icon: color(palette.colors.text_secondary),
        },
    }
}

pub fn truncate_line(text: &str, max_chars: usize) -> String {
    let first_line = text.lines().next().unwrap_or("").trim();
    let count = first_line.chars().count();
    if count <= max_chars {
        first_line.to_string()
    } else if max_chars <= 1 {
        "…".to_string()
    } else {
        let mut out: String = first_line.chars().take(max_chars - 1).collect();
        out.push('…');
        out
    }
}

/// Approximate em width of a character for the desktop UI font.
fn char_width_em(ch: char) -> f32 {
    match ch {
        '\u{1100}'..='\u{115F}'
        | '\u{2E80}'..='\u{A4CF}'
        | '\u{AC00}'..='\u{D7A3}'
        | '\u{F900}'..='\u{FAFF}'
        | '\u{FE30}'..='\u{FE4F}'
        | '\u{FF00}'..='\u{FF60}'
        | '\u{FFE0}'..='\u{FFE6}'
        | '\u{1F300}'..='\u{1FAFF}'
        | '\u{20000}'..='\u{3FFFD}' => 1.0,
        _ if ch.is_ascii() => 0.56,
        _ => 0.68,
    }
}

/// Estimate rendered text width in pixels without shaping the paragraph.
pub fn estimate_text_width(text: &str, font_size: f32) -> f32 {
    text.chars().map(|ch| char_width_em(ch) * font_size).sum()
}

/// Truncate the first line so its estimated width fits `max_px`, appending an
/// ellipsis. Character-count truncation overflows mixed CJK/ASCII rows where
/// wide glyphs take roughly twice the advance of Latin characters.
pub fn truncate_width(text: &str, max_px: f32, font_size: f32) -> String {
    let first_line = text.lines().next().unwrap_or("").trim();
    if estimate_text_width(first_line, font_size) <= max_px {
        return first_line.to_string();
    }
    let ellipsis_width = estimate_text_width("…", font_size);
    let budget = (max_px - ellipsis_width).max(0.0);
    let mut out = String::new();
    let mut used = 0.0;
    for ch in first_line.chars() {
        let width = char_width_em(ch) * font_size;
        if used + width > budget {
            break;
        }
        out.push(ch);
        used += width;
    }
    out.truncate(out.trim_end().len());
    out.push('…');
    out
}

trait ColorExt {
    fn scale_rgb(self, factor: f32) -> Color;
}

impl ColorExt for Color {
    fn scale_rgb(self, factor: f32) -> Color {
        Color::from_rgb(
            (self.r * factor).clamp(0.0, 1.0),
            (self.g * factor).clamp(0.0, 1.0),
            (self.b * factor).clamp(0.0, 1.0),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn truncate_width_keeps_text_that_fits() {
        assert_eq!(truncate_width("hello", 120.0, 14.0), "hello");
        assert_eq!(truncate_width("line\nnext", 120.0, 14.0), "line");
    }

    #[test]
    fn truncate_width_limits_wide_glyph_runs() {
        let title = "日本AV精选|母子乱伦|黑丝巨乳|中文字幕";
        let shortened = truncate_width(title, 190.0, 14.0);
        assert!(shortened.ends_with('…'));
        assert!(estimate_text_width(&shortened, 14.0) <= 190.0 + 14.0);
        assert!(shortened.chars().count() < title.chars().count());
    }

    #[test]
    fn truncate_width_keeps_more_narrow_ascii() {
        let ascii = truncate_width("FC2-PPV-very-long-series-name", 180.0, 14.0);
        let cjk = truncate_width("日本AV精选母子乱伦黑丝巨乳中文字幕合集", 180.0, 14.0);
        assert!(ascii.chars().count() > cjk.chars().count());
        assert!(ascii.ends_with('…'));
        assert!(cjk.ends_with('…'));
    }

    fn color_hex(value: Color) -> u32 {
        let channel = |value: f32| (value.clamp(0.0, 1.0) * 255.0).round() as u32;
        (channel(value.r) << 16) | (channel(value.g) << 8) | channel(value.b)
    }

    #[test]
    fn danger_and_outline_buttons_keep_visible_contrast() {
        for resolved in [ResolvedTheme::Light, ResolvedTheme::Dark] {
            let palette = ThemePalette::for_theme(resolved);
            let danger = danger_button(&palette, button::Status::Active);
            let Some(Background::Color(background)) = danger.background else {
                panic!("danger button needs a solid background");
            };
            assert!(
                tgx_desktop::theme::contrast_ratio(color_hex(background), 0xFFFFFF) >= 4.5,
                "danger button label must stay readable"
            );
            assert_eq!(danger.text_color, Color::WHITE);

            let outline = outline_button(&palette, button::Status::Active);
            assert!(outline.border.width >= 1.0);
            assert_eq!(outline.border.color, color(palette.colors.accent));
        }
    }
}
