//! Boot, config, intro, auth, lock, and recovery views.

use iced::widget::{button, column, container, row, text, text_input, Column};
use iced::{Alignment, Element, Fill, Length};

use tgx_desktop::auth::AuthScreen;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::style;
use super::view::{error_text, key_text};
use super::Message;

pub fn config_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let mut form = Column::new()
        .spacing(palette.spacing[3] as f32)
        .width(Length::Fixed(480.0));
    form = form.push(text(app.label(MessageKey::ConfigTitle)).size(24));
    form = form.push(text(app.label(MessageKey::ConfigMissing)));
    form = form.push(
        column![
            text(app.label(MessageKey::ConfigApiIdLabel)),
            text_input("123456", &app.config_form.api_id)
                .on_input(Message::ConfigApiId)
                .on_submit(Message::SaveConfig)
                .style(move |_, status| style::input(&palette, status)),
        ]
        .spacing(palette.spacing[1] as f32),
    );
    form = form.push(
        column![
            text(app.label(MessageKey::ConfigApiHashLabel)),
            text_input("32 hex characters", &app.config_form.api_hash)
                .on_input(Message::ConfigApiHash)
                .on_submit(Message::SaveConfig)
                .style(move |_, status| style::input(&palette, status)),
        ]
        .spacing(palette.spacing[1] as f32),
    );
    if let Some(error) = app.config_form.error {
        form = form
            .push(text(error_text(app, error)).color(style::color(palette.colors.status_error)));
    }
    form = form.push(
        button(text(app.label(MessageKey::ConfigSave)))
            .on_press(Message::SaveConfig)
            .padding(palette.spacing[2] as f32)
            .style(move |_, status| style::primary_button(&palette, status)),
    );
    centered(form, palette)
}

pub fn intro_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let mut form = Column::new()
        .spacing(palette.spacing[3] as f32)
        .width(Length::Fixed(460.0));
    form = form.push(text(app.label(MessageKey::IntroTitle)).size(24));
    form = form.push(
        row![
            text(app.label(MessageKey::IntroTheme)),
            button(text(app.label(MessageKey::IntroTheme)))
                .on_press(Message::CycleTheme)
                .style(move |_, status| style::secondary_button(&palette, status)),
            text(app.intro.theme.clone()),
        ]
        .spacing(palette.spacing[2] as f32)
        .align_y(Alignment::Center),
    );
    form = form.push(
        row![
            text(app.label(MessageKey::IntroLanguage)),
            button(text(app.label(MessageKey::IntroLanguage)))
                .on_press(Message::CycleLanguage)
                .style(move |_, status| style::secondary_button(&palette, status)),
            text(app.intro.language.clone()),
        ]
        .spacing(palette.spacing[2] as f32)
        .align_y(Alignment::Center),
    );
    form = form.push(
        button(text(app.label(MessageKey::IntroPhone)))
            .on_press(Message::IntroContinue)
            .padding(palette.spacing[2] as f32)
            .style(move |_, status| style::primary_button(&palette, status)),
    );
    form = form.push(text(app.label(MessageKey::QrDeferred)));
    if let Some(error) = app.intro.qr_error {
        form = form
            .push(text(error_text(app, error)).color(style::color(palette.colors.status_error)));
    }
    if app.runtime.is_none() {
        form = form.push(text(app.label(MessageKey::MainConnectingBanner)));
    }
    centered(form, palette)
}

pub fn auth_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let model = app.view_model();
    let busy = app.auth.busy;
    let mut form = Column::new()
        .spacing(palette.spacing[3] as f32)
        .width(Length::Fixed(460.0));
    form = form.push(text(app.label(model.title)).size(24));
    if let Some(subtitle) = model.subtitle {
        form = form.push(text(key_text(app, subtitle, &model.error_args)));
    }
    if let Some(error) = model.error {
        form = form.push(
            text(key_text(app, error, &model.error_args))
                .color(style::color(palette.colors.status_error)),
        );
    }
    match app.auth.screen {
        AuthScreen::Phone => {
            form = form.push(text(format!(
                "{}: {} (+{})",
                app.label(MessageKey::PhoneCountry),
                app.auth.country.name,
                app.auth.country.dial_code
            )));
            form = form.push(
                text_input(&app.label(MessageKey::PhoneLabel), &app.auth.phone_input)
                    .on_input(Message::PhoneInput)
                    .on_submit(Message::SubmitAuth)
                    .style(move |_, status| style::input(&palette, status)),
            );
            form = form.push(
                button(text(app.label(MessageKey::PhoneContinue)))
                    .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                    .padding(palette.spacing[2] as f32)
                    .style(move |_, status| style::primary_button(&palette, status)),
            );
            if model.existing_account.is_some() {
                form = form.push(
                    button(text(app.label(MessageKey::PhoneSwitchAccount)))
                        .on_press(Message::SwitchExistingAccount)
                        .style(move |_, status| style::secondary_button(&palette, status)),
                );
            }
        }
        AuthScreen::Code => {
            form = form.push(
                text_input(&app.label(MessageKey::CodeLabel), &app.auth.code)
                    .on_input(Message::CodeInput)
                    .on_submit(Message::SubmitAuth)
                    .style(move |_, status| style::input(&palette, status)),
            );
            form = form.push(
                button(text(app.label(MessageKey::CodeSubmit)))
                    .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                    .padding(palette.spacing[2] as f32)
                    .style(move |_, status| style::primary_button(&palette, status)),
            );
            if app.auth.resend_available {
                form = form.push(
                    button(text(app.label(MessageKey::CodeResend)))
                        .on_press_maybe((!busy).then_some(Message::ResendCode))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                );
            }
        }
        AuthScreen::Password => {
            if let Some(hint) = &app.auth.hint {
                form = form.push(text(hint.clone()));
            }
            form = form.push(
                text_input(&app.label(MessageKey::PasswordLabel), &app.auth.password)
                    .secure(true)
                    .on_input(Message::PasswordInput)
                    .on_submit(Message::SubmitAuth)
                    .style(move |_, status| style::input(&palette, status)),
            );
            form = form.push(
                button(text(app.label(MessageKey::PasswordSubmit)))
                    .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                    .padding(palette.spacing[2] as f32)
                    .style(move |_, status| style::primary_button(&palette, status)),
            );
        }
        AuthScreen::Signup => {
            form = form.push(text(app.label(MessageKey::SignupUnsupported)));
        }
        AuthScreen::Email => {
            form = form.push(text(app.label(MessageKey::EmailDeferred)));
        }
        AuthScreen::Qr => {
            form = form.push(text(app.label(MessageKey::QrDeferred)));
            form = form.push(text(app.label(MessageKey::QrFallbackPhone)));
        }
    }
    if busy {
        form = form.push(text(app.label(MessageKey::MainConnectingBanner)));
    }
    form = form.push(
        button(text(app.label(MessageKey::Back)))
            .on_press(Message::AuthBack)
            .style(move |_, status| style::secondary_button(&palette, status)),
    );
    centered(form, palette)
}

pub fn locked_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let model = app.view_model();
    let mut form = Column::new()
        .spacing(palette.spacing[3] as f32)
        .width(Length::Fixed(420.0));
    form = form.push(text(app.label(model.title)).size(24));
    if let Some(error) = model.error {
        form = form
            .push(text(error_text(app, error)).color(style::color(palette.colors.status_error)));
    }
    form = form.push(
        text_input(&app.label(MessageKey::PasswordLabel), &app.passcode.entry)
            .secure(true)
            .on_input(Message::LockedInput)
            .on_submit(Message::LockedSubmit)
            .style(move |_, status| style::input(&palette, status)),
    );
    form = form.push(
        button(text(app.label(MessageKey::PasswordSubmit)))
            .on_press(Message::LockedSubmit)
            .padding(palette.spacing[2] as f32)
            .style(move |_, status| style::primary_button(&palette, status)),
    );
    centered(form, palette)
}

pub fn recovery_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let model = app.view_model();
    let mut form = Column::new()
        .spacing(palette.spacing[3] as f32)
        .width(Length::Fixed(520.0));
    form = form.push(text(app.label(model.title)).size(24));
    if let Some(error) = model.error {
        form = form
            .push(text(error_text(app, error)).color(style::color(palette.colors.status_error)));
    }
    if let Some(recovery) = &app.recovery {
        form = form.push(text(recovery.failure.detail().to_string()));
    }
    form = form.push(
        row![
            button(text(app.label(MessageKey::Retry)))
                .on_press(Message::RecoverRetry)
                .style(move |_, status| style::primary_button(&palette, status)),
            button(text(app.label(MessageKey::MainRecoveryClearCache)))
                .on_press(Message::RecoverClearCache)
                .style(move |_, status| style::secondary_button(&palette, status)),
            button(text(app.label(MessageKey::MainRecoveryQuit)))
                .on_press(Message::CloseRequested)
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(palette.spacing[2] as f32),
    );
    centered(form, palette)
}

fn centered<'a>(form: Column<'a, Message>, palette: ThemePalette) -> Element<'a, Message> {
    let card = container(form)
        .padding(palette.spacing[4] as f32)
        .style(move |_| style::card(&palette));
    container(card)
        .width(Fill)
        .height(Fill)
        .center_x(Fill)
        .center_y(Fill)
        .into()
}
