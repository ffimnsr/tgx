//! Modal overlays (Logout confirmation, Clear Cache confirmation),
//! full-screen dark Photo Viewer lightbox, and floating Toast notifications.

use iced::widget::{button, column, container, image, mouse_area, row, space, stack, text, Column};
use iced::{Alignment, Color, Element, Fill, Length, Padding};

use tgx_desktop::i18n::MessageKey;
use tgx_desktop::message_list::MediaPhase;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::icons::{icon, Icon};
use super::style;
use super::Message;

pub fn logout_modal<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);
    let accent = style::color(palette.colors.accent);
    let checked = app.logout.clear_local_data;

    let checkbox = container(if checked {
        Element::from(icon(Icon::Check, 13.0, Color::WHITE))
    } else {
        Element::from(space())
    })
    .center_x(Length::Fixed(18.0))
    .center_y(Length::Fixed(18.0))
    .style(move |_| {
        container::Style::default()
            .background(if checked { accent } else { Color::TRANSPARENT })
            .border(
                iced::Border::default()
                    .color(if checked { accent } else { secondary })
                    .width(1.5)
                    .rounded(4.0),
            )
    });

    let modal = container(
        column![
            text(app.label(MessageKey::LogoutConfirm))
                .size(18)
                .font(style::font_semibold())
                .color(primary),
            button(
                row![
                    checkbox,
                    text(app.label(MessageKey::LogoutClearData))
                        .size(14)
                        .color(primary),
                ]
                .spacing(10.0)
                .align_y(Alignment::Center)
                .width(Fill),
            )
            .on_press(Message::LogoutToggleClearData)
            .padding(Padding::from([8.0, 4.0]))
            .width(Fill)
            .style(move |_, status| style::list_item_button(&palette, false, status)),
            row![
                space().width(Fill),
                button(text(app.label(MessageKey::LogoutCancel)).size(14))
                    .on_press(Message::LogoutCancel)
                    .padding(Padding::from([9.0, 16.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text(app.label(MessageKey::LogoutConfirmAction)).size(14))
                    .on_press(Message::LogoutConfirm)
                    .padding(Padding::from([9.0, 16.0]))
                    .style(move |_, status| style::danger_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        ]
        .spacing(16.0)
        .width(Fill),
    )
    .width(Length::Fixed(380.0))
    .padding(22.0)
    .style(move |_| style::modal_card(&palette));

    centered_modal(modal.into(), Message::LogoutCancel, palette)
}

pub fn clear_cache_modal<'a>(app: &'a App, palette: ThemePalette) -> Element<'a, Message> {
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let modal = container(
        column![
            text(app.label(MessageKey::MainClearCacheTitle))
                .size(18)
                .font(style::font_semibold())
                .color(primary),
            text("Removes cached local media files while keeping your Telegram session intact.")
                .size(13)
                .color(secondary),
            row![
                space().width(Fill),
                button(text(app.label(MessageKey::LogoutCancel)).size(14))
                    .on_press(Message::CancelClearCache)
                    .padding(Padding::from([9.0, 16.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text(app.label(MessageKey::MainMenuClearCache)).size(14))
                    .on_press(Message::ConfirmClearCache)
                    .padding(Padding::from([9.0, 16.0]))
                    .style(move |_, status| style::primary_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        ]
        .spacing(16.0)
        .width(Fill),
    )
    .width(Length::Fixed(380.0))
    .padding(22.0)
    .style(move |_| style::modal_card(&palette));

    centered_modal(modal.into(), Message::CancelClearCache, palette)
}

pub fn external_link_modal<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let url = app.pending_external_link.as_deref()?;
    let primary = style::color(palette.colors.text_primary);
    let secondary = style::color(palette.colors.text_secondary);

    let modal = container(
        column![
            text(app.label(MessageKey::SettingsExternalLinkConfirm))
                .size(17)
                .font(style::font_semibold())
                .color(primary),
            text(style::truncate_line(url, 80))
                .size(13)
                .color(secondary),
            row![
                space().width(Fill),
                button(text(app.label(MessageKey::SettingsExternalLinkCancel)).size(13))
                    .on_press(Message::CancelExternalLink)
                    .padding(Padding::from([8.0, 14.0]))
                    .style(move |_, status| style::secondary_button(&palette, status)),
                button(text("Open").size(13))
                    .on_press(Message::ConfirmExternalLink)
                    .padding(Padding::from([8.0, 16.0]))
                    .style(move |_, status| style::primary_button(&palette, status)),
            ]
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
        ]
        .spacing(14.0)
        .width(Fill),
    )
    .width(Length::Fixed(420.0))
    .padding(20.0)
    .style(move |_| style::modal_card(&palette));

    Some(centered_modal(
        modal.into(),
        Message::CancelExternalLink,
        palette,
    ))
}

pub fn photo_viewer_overlay<'a>(
    app: &'a App,
    palette: ThemePalette,
) -> Option<Element<'a, Message>> {
    let viewer = app.viewer()?;
    if !viewer.is_open() {
        return None;
    }
    let total = viewer.items.len();
    let position = format!("{} / {}", viewer.index + 1, total);
    let zoom_pct = format!("{:.0}%", viewer.zoom * 100.0);
    let current_item = viewer.current();
    let current_state = current_item.and_then(|item| app.main.active_media_state(item.message_id));
    let (download_status, download_button) = match current_item {
        Some(item) => {
            let (status, button) = super::views_player::viewer_download_button(
                item.message_id,
                current_state,
                Some(app),
                palette,
            );
            (status, Some(button))
        }
        None => (None, None),
    };

    let mut top_bar_row = row![
        text(position)
            .size(14)
            .font(style::font_medium())
            .color(Color::WHITE),
        space().width(Fill),
        text(zoom_pct)
            .size(12)
            .color(Color::from_rgba(1.0, 1.0, 1.0, 0.78)),
        button(icon(Icon::ZoomOut, 18.0, Color::WHITE))
            .on_press(Message::ViewerZoomOut)
            .padding(8.0)
            .style(move |_, status| style::rail_button(&palette, false, status)),
        button(icon(Icon::ZoomIn, 18.0, Color::WHITE))
            .on_press(Message::ViewerZoomIn)
            .padding(8.0)
            .style(move |_, status| style::rail_button(&palette, false, status)),
    ];
    if let Some(status) = download_status {
        top_bar_row = top_bar_row.push(status);
    }
    if let Some(button) = download_button {
        top_bar_row = top_bar_row.push(button);
    }
    top_bar_row = top_bar_row.push(
        button(icon(Icon::Close, 20.0, Color::WHITE))
            .on_press(Message::ViewerClose)
            .padding(8.0)
            .style(move |_, status| style::rail_button(&palette, false, status)),
    );
    let top_bar = container(
        top_bar_row
            .spacing(8.0)
            .align_y(Alignment::Center)
            .width(Fill),
    )
    .padding(Padding::from([12.0, 18.0]))
    .width(Fill);

    let current_path = current_item.and_then(|item| item.path.as_deref());
    let viewer_handle = current_path.and_then(|path| {
        style::cached_image_handle_with_fallback_prioritized(
            path,
            super::image_cache::VIEWER_MAX_DIM,
            super::image_cache::PRIORITY_VIEWER,
        )
        .or_else(|| {
            let fallback = current_state.and_then(|state| state.thumbnail_path())?;
            if current_path == Some(fallback) {
                return None;
            }
            style::cached_image_handle_with_fallback_prioritized(
                fallback,
                super::image_cache::THUMB_MAX_DIM,
                super::image_cache::PRIORITY_VIEWER,
            )
        })
    });
    let center_media: Element<'_, Message> = match viewer_handle {
        Some(handle) => container(
            image(handle)
                .width(Length::Fixed((540.0 * viewer.zoom).clamp(180.0, 1100.0)))
                .height(Length::Fixed((400.0 * viewer.zoom).clamp(140.0, 820.0))),
        )
        .center_x(Fill)
        .center_y(Fill)
        .into(),
        None => {
            let status = if current_path.is_some() {
                "Loading image...".to_string()
            } else if let Some(state) = current_state {
                if state.is_downloading() {
                    match state.progress() {
                        Some(progress) => {
                            format!("Downloading image... {:.0}%", progress * 100.0)
                        }
                        None => "Downloading image...".to_string(),
                    }
                } else if matches!(state.phase, MediaPhase::Failed { .. }) {
                    "Image download failed".to_string()
                } else if state.can_download() {
                    "Downloading image...".to_string()
                } else {
                    "Image not downloaded locally yet".to_string()
                }
            } else {
                "Image not downloaded locally yet".to_string()
            };
            container(
                column![
                    icon(Icon::Photo, 48.0, Color::from_rgba(1.0, 1.0, 1.0, 0.65)),
                    text(status)
                        .size(14)
                        .color(Color::from_rgba(1.0, 1.0, 1.0, 0.85)),
                ]
                .spacing(12.0)
                .align_x(Alignment::Center),
            )
            .center_x(Fill)
            .center_y(Fill)
            .into()
        }
    };

    let prev_btn = button(icon(
        Icon::ChevronLeft,
        28.0,
        if viewer.has_previous() {
            Color::WHITE
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.25)
        },
    ))
    .on_press_maybe(viewer.has_previous().then_some(Message::ViewerPrev))
    .padding(12.0)
    .style(move |_, status| style::rail_button(&palette, false, status));

    let next_btn = button(icon(
        Icon::ChevronRight,
        28.0,
        if viewer.has_next() {
            Color::WHITE
        } else {
            Color::from_rgba(1.0, 1.0, 1.0, 0.25)
        },
    ))
    .on_press_maybe(viewer.has_next().then_some(Message::ViewerNext))
    .padding(12.0)
    .style(move |_, status| style::rail_button(&palette, false, status));

    let middle = row![
        prev_btn,
        container(center_media).width(Fill).height(Fill),
        next_btn,
    ]
    .align_y(Alignment::Center)
    .width(Fill)
    .height(Fill)
    .padding(Padding::from([0.0, 12.0]));

    Some(
        container(column![top_bar, middle].width(Fill).height(Fill))
            .width(Fill)
            .height(Fill)
            .style(|_| style::lightbox_scrim())
            .into(),
    )
}

pub fn toast_overlay<'a>(app: &'a App, palette: ThemePalette) -> Option<Element<'a, Message>> {
    if app.toasts.is_empty() {
        return None;
    }
    let mut stack_col = Column::new().spacing(8.0).align_x(Alignment::Center);
    for toast in app.toasts.toasts() {
        let label = match &toast.message {
            tgx_desktop::toast::ToastMessage::Key(key) => app.label(*key),
            tgx_desktop::toast::ToastMessage::Text(text) => text.clone(),
        };
        let pill = container(
            row![
                text(label).size(13).color(Color::WHITE),
                button(icon(Icon::Close, 14.0, Color::WHITE))
                    .on_press(Message::DismissToast(toast.id))
                    .padding(4.0)
                    .style(move |_, status| style::rail_button(&palette, false, status)),
            ]
            .spacing(10.0)
            .align_y(Alignment::Center),
        )
        .padding(Padding::from([8.0, 14.0]))
        .style(move |_| style::toast_pill(&palette));

        stack_col = stack_col.push(pill);
    }

    Some(
        container(stack_col)
            .width(Fill)
            .height(Fill)
            .align_bottom(Fill)
            .center_x(Fill)
            .padding(Padding {
                bottom: 20.0,
                ..Padding::ZERO
            })
            .into(),
    )
}

fn centered_modal<'a>(
    modal: Element<'a, Message>,
    on_dismiss: Message,
    palette: ThemePalette,
) -> Element<'a, Message> {
    let backdrop = mouse_area(
        container(space())
            .width(Fill)
            .height(Fill)
            .style(move |_| style::scrim(&palette)),
    )
    .on_press(on_dismiss);

    stack![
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
