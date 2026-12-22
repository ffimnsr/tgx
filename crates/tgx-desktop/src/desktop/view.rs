//! Root view dispatch and shared text helpers.

use iced::widget::{container, text};
use iced::{Element, Fill};

use tgx_desktop::i18n::MessageKey;
use tgx_desktop::{App, Screen};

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
        .padding(palette.spacing[4] as f32)
        .style(move |_| style::root(&palette))
        .into()
}

fn loading_view() -> Element<'static, Message> {
    let palette =
        tgx_desktop::theme::ThemePalette::for_theme(tgx_desktop::theme::ResolvedTheme::Light);
    let card = container(text("tgx").size(28))
        .padding(24)
        .style(move |_| style::card(&palette));
    container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .style(move |_| style::root(&palette))
        .into()
}

fn loading_card(app: &App) -> Element<'_, Message> {
    let palette = app.theme.palette();
    let card = container(text(app.label(MessageKey::BootLoading)))
        .padding(12)
        .style(move |_| style::card(&palette));
    container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .style(move |_| style::root(&palette))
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
