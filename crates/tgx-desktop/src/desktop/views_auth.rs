//! Clean borderless Telegram Desktop Boot, Config, Intro, Auth, Lock, and
//! Recovery views.

use iced::widget::{button, column, container, row, space, svg, text, text_input, Column};
use iced::{Alignment, Border, Color, Element, Fill, Length, Padding};

use tgx_desktop::auth::AuthScreen;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::qr::encode_qr_svg;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::view::{error_text, key_text};
use super::Message;

pub fn config_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let secondary = style::color(palette.colors.text_secondary);

    let mut form = Column::new()
        .spacing(16.0)
        .width(Length::Fixed(380.0))
        .align_x(Alignment::Center);

    form = form
        .push(brand_badge(palette))
        .push(
            text(app.label(MessageKey::ConfigTitle))
                .size(22)
                .font(style::font_bold()),
        )
        .push(
            text(app.label(MessageKey::ConfigMissing))
                .size(13)
                .color(secondary),
        )
        .push(
            column![
                text(app.label(MessageKey::ConfigApiIdLabel))
                    .size(12)
                    .font(style::font_medium())
                    .color(secondary),
                text_input("123456", &app.config_form.api_id)
                    .on_input(Message::ConfigApiId)
                    .on_submit(Message::SaveConfig)
                    .padding(Padding::from([10.0, 12.0]))
                    .style(move |_, status| style::input(&palette, status)),
            ]
            .spacing(6.0)
            .width(Fill),
        )
        .push(
            column![
                text(app.label(MessageKey::ConfigApiHashLabel))
                    .size(12)
                    .font(style::font_medium())
                    .color(secondary),
                text_input("32 hex characters", &app.config_form.api_hash)
                    .on_input(Message::ConfigApiHash)
                    .on_submit(Message::SaveConfig)
                    .padding(Padding::from([10.0, 12.0]))
                    .style(move |_, status| style::input(&palette, status)),
            ]
            .spacing(6.0)
            .width(Fill),
        );

    if let Some(error) = app.config_form.error {
        form = form.push(
            text(error_text(app, error))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
    }

    form = form.push(
        button(
            container(
                text(app.label(MessageKey::ConfigSave))
                    .size(14)
                    .font(style::font_semibold()),
            )
            .center_x(Fill)
            .width(Fill),
        )
        .on_press(Message::SaveConfig)
        .padding(Padding::from([12.0, 16.0]))
        .width(Fill)
        .style(move |_, status| style::primary_button(&palette, status)),
    );

    centered_canvas(None, form, palette)
}

pub fn intro_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let secondary = style::color(palette.colors.text_secondary);
    let dark = style::is_dark(&palette);

    let top_actions = row![
        space().width(Fill),
        button(
            row![
                icon(if dark { Icon::Sun } else { Icon::Moon }, 16.0, secondary),
                text(app.intro.theme.clone()).size(12).color(secondary),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::CycleTheme)
        .padding(Padding::from([6.0, 10.0]))
        .style(move |_, status| style::icon_button(&palette, status)),
        button(
            row![
                icon(Icon::Globe, 16.0, secondary),
                text(app.intro.language.clone()).size(12).color(secondary),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::CycleLanguage)
        .padding(Padding::from([6.0, 10.0]))
        .style(move |_, status| style::icon_button(&palette, status)),
    ]
    .spacing(6.0)
    .width(Fill);

    let mut form = Column::new()
        .spacing(14.0)
        .width(Length::Fixed(340.0))
        .align_x(Alignment::Center);

    form = form
        .push(brand_badge(palette))
        .push(
            text(app.label(MessageKey::IntroTitle))
                .size(26)
                .font(style::font_bold()),
        )
        .push(
            text("Fast, native Rust Telegram Desktop client.")
                .size(14)
                .color(secondary),
        )
        .push(space().height(Length::Fixed(10.0)))
        .push(
            button(
                container(
                    text(app.label(MessageKey::IntroPhone))
                        .size(14)
                        .font(style::font_semibold()),
                )
                .center_x(Fill)
                .width(Fill),
            )
            .on_press(Message::IntroContinue)
            .padding(Padding::from([12.0, 20.0]))
            .width(Fill)
            .style(move |_, status| style::primary_button(&palette, status)),
        )
        .push(
            button(
                container(
                    text("Log in by QR Code")
                        .size(14)
                        .font(style::font_semibold()),
                )
                .center_x(Fill)
                .width(Fill),
            )
            .on_press(Message::StartQrLogin)
            .padding(Padding::from([11.0, 20.0]))
            .width(Fill)
            .style(move |_, status| style::secondary_button(&palette, status)),
        );

    if let Some(error) = app.intro.qr_error {
        form = form.push(
            text(error_text(app, error))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
    }
    if app.runtime.is_none() {
        form = form.push(
            text(app.label(MessageKey::MainConnectingBanner))
                .size(12)
                .color(secondary),
        );
    }

    centered_canvas(Some(top_actions.into()), form, palette)
}

pub fn auth_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let model = app.view_model();
    let busy = app.auth.busy;
    let secondary = style::color(palette.colors.text_secondary);

    let top_bar = row![
        button(
            row![
                icon(Icon::Back, 18.0, secondary),
                text(app.label(MessageKey::Back)).size(13).color(secondary),
            ]
            .spacing(6.0)
            .align_y(Alignment::Center),
        )
        .on_press(Message::AuthBack)
        .padding(Padding::from([6.0, 10.0]))
        .style(move |_, status| style::icon_button(&palette, status)),
        space().width(Fill),
    ]
    .width(Fill);

    let mut form = Column::new()
        .spacing(14.0)
        .width(Length::Fixed(360.0))
        .align_x(Alignment::Center);

    form = form.push(
        text(app.label(model.title))
            .size(23)
            .font(style::font_bold()),
    );
    if let Some(subtitle) = model.subtitle {
        form = form.push(
            text(key_text(app, subtitle, &model.error_args))
                .size(13)
                .color(secondary),
        );
    }
    if let Some(error) = model.error {
        form = form.push(
            text(key_text(app, error, &model.error_args))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
        if let Some(detail) = &app.auth.error_detail {
            form = form.push(text(detail.clone()).size(11).color(secondary));
        }
    }

    match app.auth.screen {
        AuthScreen::Phone => {
            form = form
                .push(
                    button(
                        row![
                            text(app.auth.country.name).size(14),
                            space().width(Fill),
                            text(format!("+{}", app.auth.country.dial_code))
                                .size(14)
                                .font(style::font_semibold())
                                .color(style::color(palette.colors.accent)),
                            icon(Icon::ChevronDown, 16.0, secondary),
                        ]
                        .spacing(8.0)
                        .align_y(Alignment::Center)
                        .width(Fill),
                    )
                    .on_press(Message::CycleCountry)
                    .padding(Padding::from([10.0, 14.0]))
                    .width(Fill)
                    .style(move |_, status| style::list_item_button(&palette, true, status)),
                )
                .push(
                    text_input(&app.label(MessageKey::PhoneLabel), &app.auth.phone_input)
                        .on_input(Message::PhoneInput)
                        .on_submit(Message::SubmitAuth)
                        .padding(Padding::from([11.0, 14.0]))
                        .style(move |_, status| style::input(&palette, status)),
                )
                .push(
                    button(
                        container(
                            text(app.label(MessageKey::PhoneContinue))
                                .size(14)
                                .font(style::font_semibold()),
                        )
                        .center_x(Fill)
                        .width(Fill),
                    )
                    .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                    .padding(Padding::from([12.0, 16.0]))
                    .width(Fill)
                    .style(move |_, status| style::primary_button(&palette, status)),
                );

            if model.existing_account.is_some() {
                form = form.push(
                    button(text(app.label(MessageKey::PhoneSwitchAccount)).size(13))
                        .on_press(Message::SwitchExistingAccount)
                        .padding(Padding::from([8.0, 14.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                );
            }
        }
        AuthScreen::Code => {
            form = form
                .push(
                    text_input(&app.label(MessageKey::CodeLabel), &app.auth.code)
                        .on_input(Message::CodeInput)
                        .on_submit(Message::SubmitAuth)
                        .padding(Padding::from([11.0, 14.0]))
                        .style(move |_, status| style::input(&palette, status)),
                )
                .push(
                    button(
                        container(
                            text(app.label(MessageKey::CodeSubmit))
                                .size(14)
                                .font(style::font_semibold()),
                        )
                        .center_x(Fill)
                        .width(Fill),
                    )
                    .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                    .padding(Padding::from([12.0, 16.0]))
                    .width(Fill)
                    .style(move |_, status| style::primary_button(&palette, status)),
                );

            if app.auth.resend_available {
                form = form.push(
                    button(text(app.label(MessageKey::CodeResend)).size(13))
                        .on_press_maybe((!busy).then_some(Message::ResendCode))
                        .padding(Padding::from([8.0, 14.0]))
                        .style(move |_, status| style::secondary_button(&palette, status)),
                );
            }
        }
        AuthScreen::Password => {
            if let Some(hint) = &app.auth.hint {
                form = form.push(text(hint.clone()).size(13).color(secondary));
            }
            form = form
                .push(
                    text_input(&app.label(MessageKey::PasswordLabel), &app.auth.password)
                        .secure(true)
                        .on_input(Message::PasswordInput)
                        .on_submit(Message::SubmitAuth)
                        .padding(Padding::from([11.0, 14.0]))
                        .style(move |_, status| style::input(&palette, status)),
                )
                .push(
                    button(
                        container(
                            text(app.label(MessageKey::PasswordSubmit))
                                .size(14)
                                .font(style::font_semibold()),
                        )
                        .center_x(Fill)
                        .width(Fill),
                    )
                    .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                    .padding(Padding::from([12.0, 16.0]))
                    .width(Fill)
                    .style(move |_, status| style::primary_button(&palette, status)),
                );
        }
        AuthScreen::Signup => {
            form = form.push(
                text(app.label(MessageKey::SignupUnsupported))
                    .size(13)
                    .color(secondary),
            );
        }
        AuthScreen::Email => {
            if let Some(pattern) = &app.auth.email_pattern {
                form = form.push(
                    text(format!("Verification email: {pattern}"))
                        .size(13)
                        .color(secondary),
                );
            }
            if app.auth.email_code_sent {
                form = form
                    .push(
                        text("Enter the verification code sent to your email.")
                            .size(13)
                            .color(secondary),
                    )
                    .push(
                        text_input("Email verification code", &app.auth.email_code)
                            .on_input(Message::EmailCodeInput)
                            .on_submit(Message::SubmitAuth)
                            .padding(Padding::from([11.0, 14.0]))
                            .style(move |_, status| style::input(&palette, status)),
                    )
                    .push(
                        button(
                            container(text("Verify Email").size(14).font(style::font_semibold()))
                                .center_x(Fill)
                                .width(Fill),
                        )
                        .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                        .padding(Padding::from([12.0, 16.0]))
                        .width(Fill)
                        .style(move |_, status| style::primary_button(&palette, status)),
                    );
            } else {
                form = form
                    .push(
                        text("Enter your email address to receive a login verification code.")
                            .size(13)
                            .color(secondary),
                    )
                    .push(
                        text_input("you@example.com", &app.auth.email_input)
                            .on_input(Message::EmailInput)
                            .on_submit(Message::SubmitAuth)
                            .padding(Padding::from([11.0, 14.0]))
                            .style(move |_, status| style::input(&palette, status)),
                    )
                    .push(
                        button(
                            container(
                                text("Send Verification Code")
                                    .size(14)
                                    .font(style::font_semibold()),
                            )
                            .center_x(Fill)
                            .width(Fill),
                        )
                        .on_press_maybe((!busy).then_some(Message::SubmitAuth))
                        .padding(Padding::from([12.0, 16.0]))
                        .width(Fill)
                        .style(move |_, status| style::primary_button(&palette, status)),
                    );
            }
        }
        AuthScreen::Qr => {
            if let Some(url) = &app.auth.qr_url {
                if let Some(svg_markup) = encode_qr_svg(url) {
                    let qr_widget = svg(svg::Handle::from_memory(svg_markup.into_bytes()))
                        .width(Length::Fixed(216.0))
                        .height(Length::Fixed(216.0));
                    form =
                        form.push(
                            container(qr_widget)
                                .padding(12.0)
                                .style(|_| container::Style {
                                    background: Some(iced::Background::Color(Color::WHITE)),
                                    border: Border {
                                        color: Color::from_rgba(0.0, 0.0, 0.0, 0.08),
                                        width: 1.0,
                                        radius: 14.0.into(),
                                    },
                                    ..Default::default()
                                }),
                        );
                }
                form = form
                    .push(
                        text("1. Open Telegram on your phone\n2. Go to Settings > Devices > Link Desktop Device\n3. Point your phone at this screen to confirm login")
                            .size(13)
                            .color(secondary),
                    )
                    .push(
                        text(format!(
                            "QR expires in {}s",
                            app.auth.qr_remaining_secs
                        ))
                        .size(12)
                        .color(secondary),
                    )
                    .push(
                        button(text("Refresh QR Code").size(13))
                            .on_press_maybe((!busy).then_some(Message::RefreshQrLogin))
                            .padding(Padding::from([8.0, 14.0]))
                            .style(move |_, status| style::secondary_button(&palette, status)),
                    );
            } else {
                form = form.push(
                    text("Generating QR login code...")
                        .size(13)
                        .color(secondary),
                );
            }
            form = form.push(
                button(
                    container(
                        text(app.label(MessageKey::QrFallbackPhone))
                            .size(13)
                            .font(style::font_semibold()),
                    )
                    .center_x(Fill)
                    .width(Fill),
                )
                .on_press(Message::QrFallbackPhone)
                .padding(Padding::from([10.0, 14.0]))
                .width(Fill)
                .style(move |_, status| style::secondary_button(&palette, status)),
            );
        }
    }

    if busy {
        form = form.push(
            text(app.label(MessageKey::MainConnectingBanner))
                .size(12)
                .color(secondary),
        );
    }

    centered_canvas(Some(top_bar.into()), form, palette)
}

pub fn locked_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let model = app.view_model();

    let lock_circle = container(icon(Icon::Lock, 32.0, Color::WHITE))
        .center_x(Length::Fixed(72.0))
        .center_y(Length::Fixed(72.0))
        .style(move |_| style::avatar_circle(palette.colors.accent, 72.0));

    let mut form = Column::new()
        .spacing(14.0)
        .width(Length::Fixed(340.0))
        .align_x(Alignment::Center);

    form = form.push(lock_circle).push(
        text(app.label(model.title))
            .size(22)
            .font(style::font_bold()),
    );
    if let Some(error) = model.error {
        form = form.push(
            text(error_text(app, error))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
    }
    form = form
        .push(
            text_input(&app.label(MessageKey::PasswordLabel), &app.passcode.entry)
                .secure(true)
                .on_input(Message::LockedInput)
                .on_submit(Message::LockedSubmit)
                .padding(Padding::from([11.0, 14.0]))
                .style(move |_, status| style::input(&palette, status)),
        )
        .push(
            button(
                container(
                    text(app.label(MessageKey::PasswordSubmit))
                        .size(14)
                        .font(style::font_semibold()),
                )
                .center_x(Fill)
                .width(Fill),
            )
            .on_press(Message::LockedSubmit)
            .padding(Padding::from([12.0, 16.0]))
            .width(Fill)
            .style(move |_, status| style::primary_button(&palette, status)),
        );

    centered_canvas(None, form, palette)
}

pub fn recovery_view<'a>(app: &'a App, palette: &ThemePalette) -> Element<'a, Message> {
    let palette = *palette;
    let model = app.view_model();
    let secondary = style::color(palette.colors.text_secondary);

    let mut form = Column::new()
        .spacing(14.0)
        .width(Length::Fixed(460.0))
        .align_x(Alignment::Center);

    form = form.push(
        text(app.label(model.title))
            .size(22)
            .font(style::font_bold()),
    );
    if let Some(error) = model.error {
        form = form.push(
            text(error_text(app, error))
                .size(13)
                .color(style::color(palette.colors.status_error)),
        );
    }
    if let Some(recovery) = &app.recovery {
        form = form.push(
            container(
                text(recovery.failure.detail().to_string())
                    .size(12)
                    .color(secondary),
            )
            .padding(12.0)
            .width(Fill)
            .style(move |_| {
                container::Style::default()
                    .background(style::color(palette.colors.surface_alt))
                    .border(iced::Border::default().rounded(8.0))
            }),
        );
    }
    form = form.push(
        row![
            button(text(app.label(MessageKey::Retry)).size(14))
                .on_press(Message::RecoverRetry)
                .padding(Padding::from([10.0, 18.0]))
                .style(move |_, status| style::primary_button(&palette, status)),
            button(text(app.label(MessageKey::MainRecoveryClearCache)).size(14))
                .on_press(Message::RecoverClearCache)
                .padding(Padding::from([10.0, 16.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
            button(text(app.label(MessageKey::MainRecoveryQuit)).size(14))
                .on_press(Message::CloseRequested)
                .padding(Padding::from([10.0, 16.0]))
                .style(move |_, status| style::secondary_button(&palette, status)),
        ]
        .spacing(10.0),
    );

    centered_canvas(None, form, palette)
}

fn brand_badge<'a>(palette: ThemePalette) -> Element<'a, Message> {
    container(icon(Icon::PaperPlane, 40.0, Color::WHITE))
        .center_x(Length::Fixed(84.0))
        .center_y(Length::Fixed(84.0))
        .style(move |_| style::avatar_circle(palette.colors.accent, 84.0))
        .into()
}

fn centered_canvas<'a>(
    top_bar: Option<Element<'a, Message>>,
    form: Column<'a, Message>,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let mut root = Column::new().width(Fill).height(Fill);
    if let Some(bar) = top_bar {
        root = root.push(
            container(bar)
                .padding(Padding::from([12.0, 16.0]))
                .width(Fill),
        );
    }
    root = root.push(
        container(form)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .padding(24.0),
    );
    container(root)
        .width(Fill)
        .height(Fill)
        .style(move |_| style::surface(&palette))
        .into()
}
