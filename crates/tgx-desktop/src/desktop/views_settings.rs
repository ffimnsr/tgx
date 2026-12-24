//! Centered Telegram Desktop Settings modal (420px card over dimmed scrim)
//! with interactive controls for Appearance, Notifications, Privacy, Data,
//! Language, Network, and About.

use iced::widget::{
    button, column, container, mouse_area, row, scrollable, space, text, Column, Row,
};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_desktop::chat_list::avatar_initials;
use tgx_desktop::i18n::MessageKey;
use tgx_desktop::media::format_size;
use tgx_desktop::menu::SettingsSection;
use tgx_desktop::theme::{ThemeMode, ThemePalette};
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::view::error_text;
use super::views_community;
use super::{Desktop, Message};

const ACCENT_PRESETS: [(&str, Option<u32>); 6] = [
    ("Default", None),
    ("Ocean", Some(0x2481CC)),
    ("Emerald", Some(0x16A34A)),
    ("Amber", Some(0xD97706)),
    ("Coral", Some(0xDC2626)),
    ("Violet", Some(0x7C3AED)),
];

const WALLPAPER_PRESETS: [(&str, Option<&str>); 4] = [
    ("Default", None),
    ("Sage", Some("sage")),
    ("Sky", Some("sky")),
    ("Sand", Some("sand")),
];

const FONT_SCALES: [u32; 4] = [90, 100, 115, 130];

pub fn settings_modal<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let section = app.main.settings.unwrap_or(SettingsSection::Account);
    let is_home = state.settings_home();
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let title_text = if is_home {
        app.label(MessageKey::MainSettingsTitle)
    } else {
        app.label(section.title_key())
    };

    let mut header_row = row![].spacing(8.0).align_y(Alignment::Center).width(Fill);
    if !is_home {
        header_row = header_row.push(
            button(icon(Icon::Back, 18.0, secondary))
                .on_press(Message::SettingsBack)
                .padding(6.0)
                .style(move |_, status| style::icon_button(&palette, status)),
        );
    }
    header_row = header_row.push(
        text(title_text)
            .size(17)
            .font(style::font_semibold())
            .color(primary),
    );
    header_row = header_row.push(space().width(Fill));
    header_row = header_row.push(
        button(icon(Icon::Close, 18.0, secondary))
            .on_press(Message::CloseSettings)
            .padding(6.0)
            .style(move |_, status| style::icon_button(&palette, status)),
    );

    let header = container(header_row)
        .padding(Padding::from([12.0, 16.0]))
        .width(Fill);

    let body: Element<'_, Message> = if is_home {
        settings_home_body(app, palette)
    } else {
        settings_section_body(app, section, palette)
    };

    let modal = container(
        column![
            header,
            style::divider_h(palette),
            scrollable(body)
                .height(Length::Shrink)
                .width(Fill)
                .style(move |_, status| style::thin_scrollable(&palette, status)),
        ]
        .width(Fill),
    )
    .width(Length::Fixed(style::SETTINGS_MODAL_WIDTH))
    .max_height(600.0)
    .style(move |_| style::modal_card(&palette));

    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(Message::CloseSettings);

    iced::widget::stack![
        backdrop,
        container(modal)
            .width(Fill)
            .height(Fill)
            .center_x(Fill)
            .center_y(Fill)
            .padding(24.0),
    ]
    .width(Fill)
    .height(Fill)
    .into()
}

fn settings_home_body<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);

    let account_label = app
        .self_peer
        .as_ref()
        .map(|p| p.display_name.clone())
        .filter(|name| !name.trim().is_empty())
        .or_else(|| app.view_model().account_label)
        .unwrap_or_else(|| app.label(MessageKey::AppTitle));
    let self_avatar = app.self_peer.as_ref().and_then(|p| p.avatar_ref.as_deref());
    let initials = avatar_initials(&account_label);
    let status = app
        .self_peer
        .as_ref()
        .and_then(|p| p.username.as_deref().map(|u| format!("@{u}")))
        .unwrap_or_else(|| {
            if app.runtime.is_some() {
                app.label(MessageKey::MainOnline)
            } else {
                app.label(MessageKey::MainOffline)
            }
        });

    let avatar = style::avatar_widget(self_avatar, initials, palette.colors.accent, 54.0, 20);

    let profile_header = container(
        row![
            avatar,
            column![
                text(style::truncate_line(&account_label, 28))
                    .size(16)
                    .font(style::font_semibold())
                    .color(primary),
                text(status).size(12).color(accent),
            ]
            .spacing(2.0),
        ]
        .spacing(14.0)
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .padding(Padding::from([16.0, 18.0]))
    .width(Fill);

    let mut list = Column::new().spacing(2.0).width(Fill);
    list = list.push(profile_header).push(style::divider_h(palette));

    let items: [(SettingsSection, Icon, Option<String>); 9] = [
        (SettingsSection::Account, Icon::User, None),
        (SettingsSection::Notifications, Icon::Bell, None),
        (SettingsSection::PrivacySecurity, Icon::Lock, None),
        (SettingsSection::Contacts, Icon::User, None),
        (
            SettingsSection::Appearance,
            Icon::Palette,
            Some(app.theme.mode().as_str().to_string()),
        ),
        (SettingsSection::DataStorage, Icon::Database, None),
        (
            SettingsSection::Language,
            Icon::Globe,
            Some(app.intro.language.clone()),
        ),
        (SettingsSection::Network, Icon::Network, None),
        (
            SettingsSection::About,
            Icon::Info,
            Some(app.about_info().build_label()),
        ),
    ];

    for (section, glyph, trailing) in items {
        let mut r = row![
            icon(glyph, 20.0, secondary),
            text(app.label(section.title_key()))
                .size(14)
                .font(style::font_medium())
                .color(primary),
            space().width(Fill),
        ]
        .spacing(14.0)
        .align_y(Alignment::Center)
        .width(Fill);

        if let Some(meta) = trailing {
            r = r.push(text(style::truncate_line(&meta, 16)).size(12).color(accent));
        }
        r = r.push(icon(Icon::ChevronRight, 16.0, secondary));

        list = list.push(
            button(r)
                .on_press(Message::OpenSettings(section))
                .padding(Padding::from([12.0, 18.0]))
                .width(Fill)
                .style(move |_, status| style::list_item_button(&palette, false, status)),
        );
    }

    list.padding(Padding {
        bottom: 8.0,
        ..Padding::ZERO
    })
    .into()
}

fn settings_section_body<'a>(
    app: &'a App,
    section: SettingsSection,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let mut col = Column::new()
        .spacing(12.0)
        .padding(Padding::from([16.0, 18.0]))
        .width(Fill);

    match section {
        SettingsSection::Account => {
            if let Some(account) = &app.view_model().account_label {
                col = col.push(info_kv("Account", account.clone(), palette));
            }
            let status = if app.runtime.is_some() {
                app.label(MessageKey::MainOnline)
            } else {
                app.label(MessageKey::MainOffline)
            };
            col = col.push(info_kv("Connection", status, palette));
            if let Some(path) = &app.session_path {
                col = col.push(info_kv(
                    "Session Path",
                    path.to_string_lossy().into_owned(),
                    palette,
                ));
            }
            col = col.push(style::divider_h(palette));
            col = col.push(
                button(
                    row![
                        icon(Icon::Logout, 18.0, Color::WHITE),
                        text(app.label(MessageKey::MainMenuLogout)).size(14),
                    ]
                    .spacing(8.0)
                    .align_y(Alignment::Center),
                )
                .on_press(Message::LogoutPrompt)
                .padding(Padding::from([10.0, 16.0]))
                .style(move |_, status| style::danger_button(&palette, status)),
            );
        }
        SettingsSection::Appearance => {
            col = col.push(section_caption("THEME", palette));
            let current_mode = app.theme.mode();
            col = col.push(
                row![
                    theme_card("System", ThemeMode::System, current_mode, palette),
                    theme_card("Day", ThemeMode::Light, current_mode, palette),
                    theme_card("Night", ThemeMode::Dark, current_mode, palette),
                ]
                .spacing(8.0)
                .width(Fill),
            );

            col = col.push(section_caption("ACCENT COLOR", palette));
            let current_accent = app.theme.accent();
            let mut swatches = Row::new().spacing(8.0).align_y(Alignment::Center);
            for (label, hex_opt) in ACCENT_PRESETS {
                let selected = current_accent == hex_opt;
                let swatch_hex = hex_opt.unwrap_or(palette.colors.accent);
                let dot = container(if selected {
                    Element::from(icon(Icon::Check, 14.0, Color::WHITE))
                } else {
                    Element::from(space())
                })
                .center_x(Length::Fixed(28.0))
                .center_y(Length::Fixed(28.0))
                .style(move |_| style::avatar_circle(swatch_hex, 28.0));

                swatches = swatches.push(
                    button(
                        column![dot, text(label).size(10).color(secondary)]
                            .spacing(3.0)
                            .align_x(Alignment::Center),
                    )
                    .on_press(Message::SetAccent(hex_opt))
                    .padding(Padding::from([4.0, 4.0]))
                    .style(move |_, status| style::list_item_button(&palette, selected, status)),
                );
            }
            col = col.push(swatches);

            col = col.push(section_caption("CHAT BACKGROUND", palette));
            let current_wp = app.theme.wallpaper();
            let mut wp_row = Row::new().spacing(8.0).width(Fill);
            for (label, wp) in WALLPAPER_PRESETS {
                let selected = current_wp == wp;
                wp_row = wp_row.push(
                    button(
                        container(
                            text(label)
                                .size(12)
                                .font(if selected {
                                    style::font_semibold()
                                } else {
                                    style::font_regular()
                                })
                                .color(if selected { accent } else { primary }),
                        )
                        .center_x(Fill)
                        .width(Fill),
                    )
                    .on_press(Message::SetWallpaper(wp.map(str::to_string)))
                    .padding(Padding::from([8.0, 10.0]))
                    .width(Fill)
                    .style(move |_, status| style::list_item_button(&palette, selected, status)),
                );
            }
            col = col.push(wp_row);

            col = col.push(section_caption("TEXT SCALE", palette));
            let scale = app.theme.font_scale_percent();
            let mut scales = Row::new().spacing(8.0).width(Fill);
            for pct in FONT_SCALES {
                let selected = scale == pct;
                scales = scales.push(
                    button(
                        container(
                            text(format!("{pct}%"))
                                .size(12)
                                .font(if selected {
                                    style::font_semibold()
                                } else {
                                    style::font_regular()
                                })
                                .color(if selected { accent } else { primary }),
                        )
                        .center_x(Fill)
                        .width(Fill),
                    )
                    .on_press(Message::SetFontScale(pct))
                    .padding(Padding::from([7.0, 8.0]))
                    .width(Fill)
                    .style(move |_, status| style::list_item_button(&palette, selected, status)),
                );
            }
            col = col.push(scales);

            col = col.push(toggle_row(
                "Reduced Motion",
                app.theme.reduced_motion(),
                Message::ToggleReducedMotion,
                palette,
            ));
        }
        SettingsSection::Notifications => {
            let n = &app.notification_settings;
            col = col
                .push(toggle_row(
                    &app.label(MessageKey::SettingsRowNotifications),
                    n.enabled,
                    Message::ToggleNotificationsEnabled,
                    palette,
                ))
                .push(toggle_row(
                    "Message Previews",
                    n.previews,
                    Message::ToggleNotificationsPreviews,
                    palette,
                ))
                .push(toggle_row(
                    "Sound",
                    n.sound,
                    Message::ToggleNotificationsSound,
                    palette,
                ))
                .push(toggle_row(
                    "Mute All Notifications",
                    n.muted,
                    Message::ToggleNotificationsMuted,
                    palette,
                ));
        }
        SettingsSection::PrivacySecurity => {
            col = col.push(info_kv(
                &app.label(MessageKey::SettingsRowPasscode),
                if app.passcode_configured() {
                    "Enabled".to_string()
                } else {
                    "Off".to_string()
                },
                palette,
            ));
            if let Some(error) = app.passcode.error {
                col = col.push(
                    text(error_text(app, error))
                        .size(12)
                        .color(style::color(palette.colors.status_error)),
                );
            }
        }
        SettingsSection::Contacts => {
            return views_community::contacts_section(app, palette);
        }
        SettingsSection::DataStorage => {
            if let Some(root) = &app.cache_root {
                col = col.push(info_kv(
                    "Media Cache Directory",
                    root.to_string_lossy().into_owned(),
                    palette,
                ));
            }
            col = col
                .push(info_kv(
                    &app.label(MessageKey::SettingsRowDownloadDir),
                    super::downloads_actions::effective_download_dir(app)
                        .to_string_lossy()
                        .into_owned(),
                    palette,
                ))
                .push(
                    button(
                        row![
                            icon(Icon::FolderOpen, 16.0, style::color(palette.colors.accent)),
                            text("Change downloads folder").size(14),
                        ]
                        .spacing(8.0)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::DownloadChangeDefaultLocation)
                    .padding(Padding::from([10.0, 14.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                )
                .push(info_kv(
                    &app.label(MessageKey::SettingsRowRetention),
                    format!("{} days", app.storage.retention_days),
                    palette,
                ))
                .push(info_kv(
                    &app.label(MessageKey::SettingsRowCache),
                    format_size(Some(app.storage.cache_limit_bytes)),
                    palette,
                ))
                .push(style::divider_h(palette))
                .push(
                    button(
                        row![
                            icon(Icon::Trash, 16.0, style::color(palette.colors.accent)),
                            text(app.label(MessageKey::MainMenuClearCache)).size(14),
                        ]
                        .spacing(8.0)
                        .align_y(Alignment::Center),
                    )
                    .on_press(Message::RequestClearCache)
                    .padding(Padding::from([10.0, 14.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                );
        }
        SettingsSection::Language => {
            let locales = app.supported_locales();
            for locale in locales {
                let selected = locale == app.intro.language;
                let mut r = row![
                    text(locale.clone())
                        .size(14)
                        .font(if selected {
                            style::font_semibold()
                        } else {
                            style::font_regular()
                        })
                        .color(primary),
                    space().width(Fill),
                ]
                .align_y(Alignment::Center)
                .width(Fill);
                if selected {
                    r = r.push(icon(Icon::Check, 16.0, accent));
                }
                col = col.push(
                    button(r)
                        .on_press(Message::SelectLanguage(locale))
                        .padding(Padding::from([10.0, 12.0]))
                        .width(Fill)
                        .style(move |_, status| {
                            style::list_item_button(&palette, selected, status)
                        }),
                );
            }
        }
        SettingsSection::Network => {
            col = col.push(
                text(app.label(MessageKey::SettingsRowNetworkDeferred))
                    .size(13)
                    .color(secondary),
            );
        }
        SettingsSection::About => {
            let info = app.about_info();
            col = col
                .push(info_kv("Version", info.build_label(), palette))
                .push(info_kv(
                    &app.label(MessageKey::AboutLogLocation),
                    info.log_location,
                    palette,
                ))
                .push(info_kv("License", info.licenses.to_string(), palette))
                .push(style::divider_h(palette))
                .push(section_caption("KNOWN LIMITATIONS", palette));
            for limitation in info.known_limitations {
                col = col.push(text(format!("• {limitation}")).size(12).color(secondary));
            }
        }
    }

    col.into()
}

fn section_caption<'a>(label: &'a str, palette: ThemePalette) -> Element<'a, Message> {
    text(label)
        .size(11)
        .font(style::font_semibold())
        .color(style::color(palette.colors.accent))
        .into()
}

fn info_kv<'a>(label: &str, value: String, palette: ThemePalette) -> Element<'a, Message> {
    column![
        text(label.to_string())
            .size(11)
            .color(style::color(palette.colors.text_secondary)),
        text(value)
            .size(14)
            .color(style::color(palette.colors.text_primary)),
    ]
    .spacing(2.0)
    .width(Fill)
    .into()
}

fn theme_card<'a>(
    label: &'a str,
    mode: ThemeMode,
    current: ThemeMode,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let selected = mode == current;
    let accent = style::color(palette.colors.accent);
    let primary = style::color(palette.colors.text_primary);
    let preview_bg = match mode {
        ThemeMode::Light => 0xE6EBEE,
        ThemeMode::Dark => 0x0E1621,
        ThemeMode::System => palette.colors.surface_alt,
    };

    let swatch = container(space())
        .width(Fill)
        .height(Length::Fixed(34.0))
        .style(move |_| {
            container::Style::default()
                .background(style::color(preview_bg))
                .border(
                    iced::Border::default()
                        .color(if selected {
                            accent
                        } else {
                            style::color(palette.colors.border)
                        })
                        .width(if selected { 2.0 } else { 1.0 })
                        .rounded(6.0),
                )
        });

    button(
        column![
            swatch,
            text(label)
                .size(12)
                .font(if selected {
                    style::font_semibold()
                } else {
                    style::font_regular()
                })
                .color(if selected { accent } else { primary }),
        ]
        .spacing(6.0)
        .align_x(Alignment::Center)
        .width(Fill),
    )
    .on_press(Message::SetThemeMode(mode))
    .padding(6.0)
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, selected, status))
    .into()
}

fn toggle_row<'a>(
    label: &str,
    checked: bool,
    on_press: Message,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let track_bg = if checked {
        style::color(palette.colors.accent)
    } else {
        style::color(palette.colors.badge_muted)
    };
    let knob = container(space())
        .width(Length::Fixed(14.0))
        .height(Length::Fixed(14.0))
        .style(|_| {
            container::Style::default()
                .background(Color::WHITE)
                .border(iced::Border::default().rounded(7.0))
        });

    let switch = container(
        row![
            if checked {
                Element::from(space().width(Fill))
            } else {
                Element::from(space().width(Length::Fixed(0.0)))
            },
            knob,
            if checked {
                Element::from(space().width(Length::Fixed(0.0)))
            } else {
                Element::from(space().width(Fill))
            },
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .width(Length::Fixed(34.0))
    .height(Length::Fixed(18.0))
    .padding(2.0)
    .style(move |_| style::pill_badge(track_bg, Color::WHITE));

    button(
        row![
            text(label.to_string())
                .size(14)
                .color(style::color(palette.colors.text_primary)),
            space().width(Fill),
            switch,
        ]
        .align_y(Alignment::Center)
        .width(Fill),
    )
    .on_press(on_press)
    .padding(Padding::from([10.0, 8.0]))
    .width(Fill)
    .style(move |_, status| style::list_item_button(&palette, false, status))
    .into()
}
