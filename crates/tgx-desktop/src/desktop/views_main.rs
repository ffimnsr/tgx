//! Edge-to-edge Telegram Desktop main shell layout composing the folder rail,
//! chat list, active chat pane, optional right info panel, and stacked overlays
//! (navigation drawer, settings modal, confirmation dialogs, photo viewer, toasts).

use iced::widget::{container, mouse_area, row, space, stack, text, Column, Row};
use iced::{Element, Fill, Padding};

use tgx_desktop::layout::InfoPanelPlacement;
use tgx_desktop::theme::ThemePalette;
use tgx_desktop::App;

use super::style;
use super::view::error_text;
use super::{
    views_bookmarks, views_calls, views_chat, views_chat_list, views_context_menu, views_downloads,
    views_drawer, views_info, views_local_folders, views_news, views_overlays, views_player,
    views_rail, views_settings, Desktop, Message,
};

pub fn main_view<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: &ThemePalette,
) -> Element<'a, Message> {
    let palette = *palette;

    // Short-circuit building the hidden background shell (rail, chat list,
    // virtualized messages, composer) while an opaque full-screen media/photo
    // viewer covers the window — avoids rebuilding the entire UI tree at
    // 30–60fps during video playback.
    if let Some(player_overlay) = views_player::media_viewer_overlay(state, palette) {
        let mut layers: Vec<Element<'_, Message>> = vec![player_overlay];
        if let Some(toasts) = views_overlays::toast_overlay(app, palette) {
            layers.push(toasts);
        }
        return stack(layers).width(Fill).height(Fill).into();
    }
    if let Some(viewer) = views_overlays::photo_viewer_overlay(app, palette) {
        let mut layers: Vec<Element<'_, Message>> = vec![viewer];
        if let Some(toasts) = views_overlays::toast_overlay(app, palette) {
            layers.push(toasts);
        }
        return stack(layers).width(Fill).height(Fill).into();
    }

    let panes = app.main.visible_panes();
    let main_content: Element<'_, Message> = if app.main.news.open {
        views_news::news_view(state, app, palette)
    } else {
        let mut body = Row::new().spacing(0.0).height(Fill).width(Fill);

        if panes.folder_rail {
            body = body.push(views_rail::folder_rail(app, palette));
            body = body.push(style::divider_v(palette));
        }

        if panes.chat_list {
            body = body.push(views_chat_list::chat_list_pane(app, palette));
            if app.main.layout.split_view {
                body = body.push(style::divider_v(palette));
            }
        }

        if app.main.layout.split_view || panes.chat_pane {
            body = body.push(views_chat::chat_pane(state, app, palette));
        }

        let info_docked = panes.info_panel
            && matches!(
                app.main.layout.info_panel,
                InfoPanelPlacement::Side | InfoPanelPlacement::NarrowPane
            );
        if info_docked {
            if app.main.layout.info_panel == InfoPanelPlacement::Side {
                body = body.push(style::divider_v(palette));
            }
            body = body.push(views_info::info_panel(state, app, palette));
        }
        body.into()
    };

    let mut shell = Column::new().width(Fill).height(Fill).push(main_content);
    if let Some(status) = state.status_error() {
        shell = shell.push(
            container(
                text(error_text(app, status))
                    .size(12)
                    .color(style::color(palette.colors.status_error)),
            )
            .padding(Padding::from([4.0, 12.0]))
            .width(Fill)
            .style(move |_| style::surface(&palette)),
        );
    }

    let mut layers: Vec<Element<'_, Message>> = vec![shell.into()];

    // Medium breakpoint info panel overlays the right side over a scrim.
    if panes.info_panel && app.main.layout.info_panel == InfoPanelPlacement::Overlay {
        let backdrop = mouse_area(
            container(space())
                .width(Fill)
                .height(Fill)
                .style(move |_| style::scrim(&palette)),
        )
        .on_press(Message::CloseInfoPanel);

        layers.push(
            row![backdrop, views_info::info_panel(state, app, palette)]
                .width(Fill)
                .height(Fill)
                .into(),
        );
    }

    if app.main.menu.open {
        layers.push(views_drawer::drawer_overlay(state, app, palette));
    }

    if app.main.settings.is_some() {
        layers.push(views_settings::settings_modal(state, app, palette));
    }

    if app.is_confirming_clear_cache() {
        layers.push(views_overlays::clear_cache_modal(app, palette));
    }

    if app.logout.visible {
        layers.push(views_overlays::logout_modal(app, palette));
    }

    if let Some(ctx_menu) = views_context_menu::message_context_menu_overlay(app, palette) {
        layers.push(ctx_menu);
    }

    if let Some(chat_list_menu) = views_context_menu::chat_list_context_menu_overlay(app, palette) {
        layers.push(chat_list_menu);
    }

    if let Some(header_menu) = views_context_menu::chat_header_menu_overlay(app, palette) {
        layers.push(header_menu);
    }

    if let Some(select_modal) = views_context_menu::select_text_modal(state, palette) {
        layers.push(select_modal);
    }

    if let Some(fwd_modal) = views_context_menu::forward_picker_modal(state, app, palette) {
        layers.push(fwd_modal);
    }

    if let Some(del_modal) = views_context_menu::delete_confirm_modal(app, palette) {
        layers.push(del_modal);
    }

    if let Some(instant_view) = super::views_tools::instant_view_modal(app, palette) {
        layers.push(instant_view);
    }

    if let Some(external_link) = views_overlays::external_link_modal(app, palette) {
        layers.push(external_link);
    }

    if let Some(downloads) = views_downloads::downloads_modal(app, palette) {
        layers.push(downloads);
    }

    if let Some(location) = views_downloads::download_location_modal(app, palette) {
        layers.push(location);
    }

    if let Some(bookmarks) = views_bookmarks::bookmarks_modal(app, palette) {
        layers.push(bookmarks);
    }

    if let Some(local_folders) = views_local_folders::local_folders_modal(app, palette) {
        layers.push(local_folders);
    }

    if let Some(call) = views_calls::call_overlay(state, app, palette) {
        layers.push(call);
    }

    if let Some(toasts) = views_overlays::toast_overlay(app, palette) {
        layers.push(toasts);
    }

    stack(layers).width(Fill).height(Fill).into()
}

/// Detached chat window view: the chat pane plus its overlays (context menus,
/// info panel, instant view/translation dialogs, media viewer, toasts) without
/// the rail or chat list.
pub fn detached_chat_view<'a>(
    state: &'a Desktop,
    app: &'a App,
    palette: &ThemePalette,
) -> Element<'a, Message> {
    let palette = *palette;

    if let Some(player_overlay) = views_player::media_viewer_overlay(state, palette) {
        let mut layers: Vec<Element<'_, Message>> = vec![player_overlay];
        if let Some(toasts) = views_overlays::toast_overlay(app, palette) {
            layers.push(toasts);
        }
        return stack(layers).width(Fill).height(Fill).into();
    }
    if let Some(viewer) = views_overlays::photo_viewer_overlay(app, palette) {
        let mut layers: Vec<Element<'_, Message>> = vec![viewer];
        if let Some(toasts) = views_overlays::toast_overlay(app, palette) {
            layers.push(toasts);
        }
        return stack(layers).width(Fill).height(Fill).into();
    }

    let mut layers: Vec<Element<'_, Message>> = vec![views_chat::chat_pane(state, app, palette)];

    if app.main.info_panel.is_some() {
        let backdrop = mouse_area(
            container(space())
                .width(Fill)
                .height(Fill)
                .style(move |_| style::scrim(&palette)),
        )
        .on_press(Message::CloseInfoPanel);
        layers.push(
            row![backdrop, views_info::info_panel(state, app, palette)]
                .width(Fill)
                .height(Fill)
                .into(),
        );
    }

    if let Some(ctx_menu) = views_context_menu::message_context_menu_overlay(app, palette) {
        layers.push(ctx_menu);
    }
    if let Some(header_menu) = views_context_menu::chat_header_menu_overlay(app, palette) {
        layers.push(header_menu);
    }
    if let Some(select_modal) = views_context_menu::select_text_modal(state, palette) {
        layers.push(select_modal);
    }
    if let Some(fwd_modal) = views_context_menu::forward_picker_modal(state, app, palette) {
        layers.push(fwd_modal);
    }
    if let Some(del_modal) = views_context_menu::delete_confirm_modal(app, palette) {
        layers.push(del_modal);
    }
    if let Some(instant_view) = super::views_tools::instant_view_modal(app, palette) {
        layers.push(instant_view);
    }
    if let Some(external_link) = views_overlays::external_link_modal(app, palette) {
        layers.push(external_link);
    }
    if let Some(bookmarks) = views_bookmarks::bookmarks_modal(app, palette) {
        layers.push(bookmarks);
    }
    if let Some(local_folders) = views_local_folders::local_folders_modal(app, palette) {
        layers.push(local_folders);
    }
    if let Some(call) = views_calls::call_overlay(state, app, palette) {
        layers.push(call);
    }
    if let Some(toasts) = views_overlays::toast_overlay(app, palette) {
        layers.push(toasts);
    }

    container(stack(layers).width(Fill).height(Fill))
        .width(Fill)
        .height(Fill)
        .style(move |_| style::root(&palette))
        .into()
}
