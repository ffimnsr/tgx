//! Root view dispatch and shared text helpers.

use iced::widget::{column, container, text};
use iced::{Alignment, Color, Element, Fill, Length};

use tgx_desktop::i18n::MessageKey;
use tgx_desktop::{App, Screen};

use super::icons::{icon, Icon};
use super::style;
use super::views_auth;
use super::views_main;
use super::{Desktop, Message};

pub fn view(state: &Desktop) -> Element<'_, Message> {
    let Some(app) = state.app() else {
        return loading_view();
    };
    let palette = app.theme.palette();
    let content = match app.screen {
        Screen::Boot => loading_card(app),
        Screen::Config => views_auth::config_view(app, &palette),
        Screen::Intro => views_auth::intro_view(app, &palette),
        Screen::Auth => views_auth::auth_view(app, &palette),
        Screen::Locked => views_auth::locked_view(app, &palette),
        Screen::Main => views_main::main_view(state, app, &palette),
        Screen::Recovery => views_auth::recovery_view(app, &palette),
    };
    container(content)
        .width(Fill)
        .height(Fill)
        .style(move |_| style::root(&palette))
        .into()
}

fn loading_view() -> Element<'static, Message> {
    let palette =
        tgx_desktop::theme::ThemePalette::for_theme(tgx_desktop::theme::ResolvedTheme::Light);
    let badge = container(icon(Icon::PaperPlane, 36.0, Color::WHITE))
        .width(Length::Fixed(76.0))
        .height(Length::Fixed(76.0))
        .center_x(Fill)
        .center_y(Fill)
        .style(move |_| style::avatar_circle(palette.colors.accent, 76.0));
    container(
        column![badge, text("tgx").size(22).font(style::font_bold())]
            .spacing(12.0)
            .align_x(Alignment::Center),
    )
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}

fn loading_card(app: &App) -> Element<'_, Message> {
    let palette = app.theme.palette();
    let badge = container(icon(Icon::PaperPlane, 36.0, Color::WHITE))
        .width(Length::Fixed(76.0))
        .height(Length::Fixed(76.0))
        .center_x(Fill)
        .center_y(Fill)
        .style(move |_| style::avatar_circle(palette.colors.accent, 76.0));
    container(
        column![
            badge,
            text(app.label(MessageKey::BootLoading))
                .size(14)
                .color(style::color(palette.colors.text_secondary)),
        ]
        .spacing(14.0)
        .align_x(Alignment::Center),
    )
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .style(move |_| style::surface(&palette))
    .into()
}

pub(crate) fn key_text(app: &App, key: MessageKey, args: &[(String, String)]) -> String {
    let mut value = app.label(key);
    for (name, replacement) in args {
        value = value.replace(&format!("{{{name}}}"), replacement);
    }
    value
}

pub(crate) fn error_text(app: &App, key: MessageKey) -> String {
    key_text(app, key, &[])
}
