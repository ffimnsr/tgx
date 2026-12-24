//! Widget styles scoped to the download manager modal and transfer cards.

use iced::widget::{button, container};
use iced::{Background, Border, Color, Shadow};

use tgx_desktop::theme::ThemePalette;

use crate::desktop::style;

pub(super) fn modal_card_framed(palette: &ThemePalette) -> container::Style {
    let mut card = style::modal_card(palette);
    card.border = Border::default()
        .color(style::color_alpha(palette.colors.border, 0.9))
        .width(1.0)
        .rounded(14.0);
    card
}

pub(super) fn outlined_button(
    palette: &ThemePalette,
    status: button::Status,
    text_override: Option<Color>,
) -> button::Style {
    let background = match status {
        button::Status::Hovered => style::color(palette.colors.surface_hover),
        button::Status::Pressed => style::color(palette.colors.border),
        _ => style::color(palette.colors.surface),
    };
    let text_color = text_override.unwrap_or_else(|| style::color(palette.colors.text_primary));
    button::Style {
        background: Some(Background::Color(background)),
        text_color,
        border: Border::default()
            .color(style::color_alpha(palette.colors.border, 0.95))
            .width(1.0)
            .rounded(8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub(super) fn tinted_action_button(status: button::Status, tint_hex: u32) -> button::Style {
    let alpha = match status {
        button::Status::Hovered => 0.22,
        button::Status::Pressed => 0.30,
        _ => 0.12,
    };
    button::Style {
        background: Some(Background::Color(style::color_alpha(tint_hex, alpha))),
        text_color: style::color(tint_hex),
        border: Border::default()
            .color(style::color_alpha(tint_hex, 0.32))
            .width(1.0)
            .rounded(8.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub(super) fn filter_chip_style(
    palette: &ThemePalette,
    selected: bool,
    status: button::Status,
) -> button::Style {
    let (bg, border_color) = if selected {
        let alpha = match status {
            button::Status::Hovered => 0.20,
            button::Status::Pressed => 0.26,
            _ => 0.14,
        };
        (
            style::color_alpha(palette.colors.accent, alpha),
            style::color_alpha(palette.colors.accent, 0.45),
        )
    } else {
        let bg = match status {
            button::Status::Hovered => style::color(palette.colors.surface_hover),
            button::Status::Pressed => style::color(palette.colors.surface_alt),
            _ => style::color(palette.colors.surface_alt),
        };
        (bg, style::color_alpha(palette.colors.border, 0.75))
    };
    button::Style {
        background: Some(Background::Color(bg)),
        text_color: if selected {
            style::color(palette.colors.accent)
        } else {
            style::color(palette.colors.text_secondary)
        },
        border: Border::default()
            .color(border_color)
            .width(1.0)
            .rounded(9.0),
        shadow: Shadow::default(),
        snap: true,
    }
}

pub(super) fn compact_icon_button(palette: &ThemePalette, status: button::Status) -> button::Style {
    let background = match status {
        button::Status::Hovered => Some(Background::Color(style::color(
            palette.colors.surface_hover,
        ))),
        button::Status::Pressed => Some(Background::Color(style::color(palette.colors.border))),
        button::Status::Disabled => None,
        _ => Some(Background::Color(style::color(palette.colors.surface))),
    };
    button::Style {
        background,
        text_color: style::color(palette.colors.text_secondary),
        border: Border::default()
            .color(if matches!(status, button::Status::Disabled) {
                style::color_alpha(palette.colors.border, 0.4)
            } else {
                style::color_alpha(palette.colors.border, 0.9)
            })
            .width(1.0)
            .rounded(7.0),
        shadow: Shadow::default(),
        snap: true,
    }
}
