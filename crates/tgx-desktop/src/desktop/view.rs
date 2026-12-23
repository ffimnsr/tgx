//! Root view dispatch and shared text helpers.

use iced::widget::{column, container, text};
use iced::{Alignment, Color, Element, Fill};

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
    container(
        column![
            icon(Icon::Flame, 84.0, Color::WHITE),
            text("tgx")
                .size(24)
                .font(style::font_bold())
                .color(Color::WHITE),
        ]
        .spacing(12.0)
        .align_x(Alignment::Center),
    )
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .style(|_| style::splash_screen())
    .into()
}

fn loading_card(app: &App) -> Element<'_, Message> {
    container(
        column![
            icon(Icon::Flame, 84.0, Color::WHITE),
            text(app.label(MessageKey::BootLoading))
                .size(14)
                .color(Color::from_rgba(1.0, 1.0, 1.0, 0.88)),
        ]
        .spacing(14.0)
        .align_x(Alignment::Center),
    )
    .width(Fill)
    .height(Fill)
    .center_x(Fill)
    .center_y(Fill)
    .style(|_| style::splash_screen())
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
