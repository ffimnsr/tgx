//! Maps the headless design tokens to iced colors, themes, and widget styles.

use iced::theme::Palette;
use iced::widget::{button, container, text_input};
use iced::{Background, Border, Color, Shadow, Theme};

use tgx_desktop::theme::{ResolvedTheme, ThemePalette};

pub fn color(hex: u32) -> Color {
    Color::from_rgb8((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

pub fn iced_theme(palette: &ThemePalette) -> Theme {
    let colors = &palette.colors;
    Theme::custom(
        "tgx",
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

pub fn root(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.background))
        .color(color(palette.colors.text_primary))
}

pub fn card(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.surface))
        .color(color(palette.colors.text_primary))
        .border(
            Border::default()
                .color(color(palette.colors.border))
                .width(1.0)
                .rounded(palette.radius_medium as f32),
        )
}

pub fn pane(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.surface))
        .color(color(palette.colors.text_primary))
        .border(
            Border::default()
                .color(color(palette.colors.border))
                .width(1.0)
                .rounded(palette.radius_small as f32),
        )
}

pub fn banner(palette: &ThemePalette) -> container::Style {
    container::Style::default()
        .background(color(palette.colors.bubble_outgoing))
        .color(color(palette.colors.text_primary))
        .border(
            Border::default()
                .color(color(palette.colors.accent))
                .width(1.0)
                .rounded(palette.radius_small as f32),
        )
}

pub fn bubble(palette: &ThemePalette, outbound: bool) -> container::Style {
    let background = if outbound {
        palette.colors.bubble_outgoing
    } else {
        palette.colors.bubble_incoming
    };
    container::Style::default()
        .background(color(background))
        .color(color(palette.colors.text_primary))
        .border(
            Border::default()
                .color(color(palette.colors.border))
                .width(1.0)
                .rounded(palette.radius_medium as f32),
        )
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
        border: Border::default().rounded(palette.radius_small as f32),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn secondary_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => color(palette.colors.surface_alt),
        button::Status::Pressed => color(palette.colors.border),
        button::Status::Disabled => color(palette.colors.background),
        _ => color(palette.colors.surface),
    };
    button::Style {
        background: Some(Background::Color(background)),
        text_color: if matches!(status, button::Status::Disabled) {
            color(palette.colors.text_secondary)
        } else {
            color(palette.colors.text_primary)
        },
        border: Border::default()
            .color(color(palette.colors.border))
            .width(1.0)
            .rounded(palette.radius_small as f32),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub fn input(palette: &ThemePalette, status: text_input::Status) -> text_input::Style {
    let border_color = match status {
        text_input::Status::Focused { .. } => color(palette.colors.accent),
        _ => color(palette.colors.border),
    };
    text_input::Style {
        background: Background::Color(color(palette.colors.background)),
        border: Border::default()
            .color(border_color)
            .width(1.0)
            .rounded(palette.radius_small as f32),
        icon: color(palette.colors.text_secondary),
        placeholder: color(palette.colors.text_secondary),
        value: color(palette.colors.text_primary),
        selection: color(palette.colors.accent),
    }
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
